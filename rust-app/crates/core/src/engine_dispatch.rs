//! Command dispatch router for [`crate::engine::CoreEngine`].

use std::time::Instant;

use compact_str::CompactString;
use luxurygram_domain::{
    AccountNetworkPower, ArchivePageQuery, ArchiveTopicScope, AuthState, CoreCommand, CoreEvent,
    GeneralToggles, SendSoundOverride, SpyToggles, ToggleState,
};
use luxurygram_l10n::{LangKey, translate};
use smallvec::SmallVec;
use zeroize::Zeroizing;

use crate::accounts::QueuedAccountAction;
use crate::engine::{EngineState, configure_filters_from_settings};
use crate::engine_features::{handle_load_media_viewer, handle_select_between};
use crate::engine_media_ops::{
    dispatch_wave5_command, handle_mark_read, handle_send_media, is_receive_only_blocked,
    sync_receive_only_transport,
};
use crate::engine_ops::{
    handle_delete_messages, handle_forward_messages, handle_send_text, ingest_and_filter_page,
    sync_webapp_proxy,
};
use crate::engine_prefetch::{
    ensure_qr_poller, spawn_avatar_prefetch, spawn_media_prefetch, stop_qr_poller,
};
use crate::engine_preview::proxy_to_webapp_config;
use crate::engine_updates::sync_account_workspace;
use crate::runtime::StorageWriteOp;
use crate::watcher::WatchedDialogState;

pub(crate) fn handle_command(
    state: &mut EngineState,
    cmd: CoreCommand,
    queue_depth: usize,
) -> bool {
    let stop = match &cmd {
        CoreCommand::Shutdown => true,
        CoreCommand::StartQrLogin
        | CoreCommand::PollQrLogin
        | CoreCommand::SubmitBotToken { .. }
        | CoreCommand::SubmitPhone { .. }
        | CoreCommand::SubmitAuthCode { .. }
        | CoreCommand::SubmitPassword { .. }
        | CoreCommand::SelectAccount { .. }
        | CoreCommand::SelectFolder { .. }
        | CoreCommand::SelectChat { .. }
        | CoreCommand::RequestHistoryPage { .. } => {
            dispatch_nav_and_auth(state, cmd);
            false
        }
        CoreCommand::SendTextMessage { .. }
        | CoreCommand::SendMediaMessage { .. }
        | CoreCommand::EditMessage { .. }
        | CoreCommand::DeleteMessages { .. }
        | CoreCommand::ForwardMessages { .. }
        | CoreCommand::MarkReadLocalOrServer { .. }
        | CoreCommand::SelectBetweenMessages { .. }
        | CoreCommand::LoadMediaViewer { .. }
        | CoreCommand::Search { .. }
        | CoreCommand::ClearMessageMediaCache { .. } => {
            dispatch_messaging(state, cmd);
            false
        }
        _ => {
            dispatch_settings_and_network(state, cmd);
            false
        }
    };
    if stop {
        return true;
    }
    state.publish_snapshot(queue_depth);
    false
}

fn apply_auth_outcome(
    state: &mut EngineState,
    res: Result<AuthState, luxurygram_domain::DomainError>,
) {
    match res {
        Ok(next_auth) => {
            match &next_auth {
                AuthState::QrTokenPending { .. } => ensure_qr_poller(state),
                AuthState::Authorized { account } => {
                    stop_qr_poller(&state.qr_poll_running, &state.qr_stop_notify);
                    sync_account_workspace(state, *account);
                }
                _ => stop_qr_poller(&state.qr_poll_running, &state.qr_stop_notify),
            }
            state.auth = next_auth.clone();
            state.publisher.emit(CoreEvent::AuthChanged(next_auth));
        }
        Err(err) => state.emit_error(&err),
    }
}

fn dispatch_nav_and_auth(state: &mut EngineState, cmd: CoreCommand) {
    match cmd {
        CoreCommand::StartQrLogin
        | CoreCommand::PollQrLogin
        | CoreCommand::SubmitBotToken { .. } => dispatch_qr_or_bot_auth(state, cmd),
        CoreCommand::SubmitPhone { phone } => {
            let key = state.current_session_key();
            match state
                .pools
                .tokio_handle()
                .block_on(state.ports.transport.request_login_code(&key, &phone))
            {
                Ok(next_auth) => {
                    state.auth = next_auth.clone();
                    state.publisher.emit(CoreEvent::AuthChanged(next_auth));
                }
                Err(err) => state.emit_error(&err),
            }
        }
        CoreCommand::SubmitAuthCode { code } => {
            if code.trim().is_empty() {
                state.emit_error(&"verification code must not be empty");
                return;
            }
            let key = state.current_session_key();
            let res = state
                .pools
                .tokio_handle()
                .block_on(state.ports.transport.verify_auth_code(&key, code.trim()));
            apply_auth_outcome(state, res);
        }
        CoreCommand::SubmitPassword { password } => {
            if password.is_empty() {
                state.emit_error(&"2FA password must not be empty");
                return;
            }
            let key = state.current_session_key();
            let secret = Zeroizing::new(password.to_string());
            let res = state.pools.tokio_handle().block_on(
                state
                    .ports
                    .transport
                    .verify_2fa_password(&key, secret.as_str()),
            );
            apply_auth_outcome(state, res);
        }
        CoreCommand::SelectAccount { account } => {
            if let Err(err) = state.accounts.select_account(account) {
                state.emit_error(&err);
            } else if !matches!(state.auth, AuthState::LoggedOut)
                && !state.subscribed_accounts.contains(&account)
            {
                sync_account_workspace(state, account);
            }
        }
        CoreCommand::SelectFolder { folder_id } => {
            state.active_folder_id = folder_id;
        }
        CoreCommand::SelectChat { peer, topic } => {
            state.active_chat = Some(peer);
            state.active_topic = topic;
            if state.timeline.chunk(peer, topic).is_none()
                && let Some(acc) = state.accounts.active_account()
                && let Ok(page) = state.pools.tokio_handle().block_on(
                    state
                        .ports
                        .transport
                        .fetch_history_page(acc, peer, topic, None, 50),
                )
            {
                if state.start_mode == crate::engine::EngineStartMode::Live {
                    spawn_media_prefetch(state, acc, &page);
                    let senders: Vec<_> = page.iter().map(|m| m.sender).collect();
                    spawn_avatar_prefetch(state, acc, senders);
                }
                ingest_and_filter_page(state, acc, peer, topic, page);
            }
        }
        CoreCommand::RequestHistoryPage {
            peer,
            before_msg_id,
            limit,
        } => handle_request_history_page(state, peer, before_msg_id, limit),
        _ => {}
    }
}

fn dispatch_qr_or_bot_auth(state: &mut EngineState, cmd: CoreCommand) {
    let key = state.current_session_key();
    let res = match cmd {
        CoreCommand::StartQrLogin => state
            .pools
            .tokio_handle()
            .block_on(state.ports.transport.export_qr_login(&key)),
        CoreCommand::PollQrLogin => state
            .pools
            .tokio_handle()
            .block_on(state.ports.transport.poll_qr_login(&key)),
        CoreCommand::SubmitBotToken { token } => {
            let trimmed = token.trim();
            if trimmed.is_empty() || !trimmed.contains(':') {
                state.emit_error(&"bot token must have <id>:<secret> format");
                return;
            }
            state
                .pools
                .tokio_handle()
                .block_on(state.ports.transport.import_bot_token(&key, trimmed))
        }
        _ => return,
    };
    apply_auth_outcome(state, res);
}

fn handle_request_history_page(
    state: &mut EngineState,
    peer: luxurygram_domain::PeerId,
    before_msg_id: luxurygram_domain::MsgId,
    limit: u16,
) {
    let topic = state.active_topic;
    let Some(acc) = state.accounts.active_account() else {
        return;
    };
    let started = Instant::now();
    let mut combined = state
        .pools
        .tokio_handle()
        .block_on(state.ports.transport.fetch_history_page(
            acc,
            peer,
            topic,
            Some(before_msg_id),
            limit,
        ))
        .unwrap_or_default();
    let query = ArchivePageQuery {
        account: acc,
        dialog: peer,
        topic_scope: ArchiveTopicScope::TopicWithLegacyFallback(topic),
        max_msg_id: Some(before_msg_id),
        limit,
    };
    if let Ok(deleted) = state
        .pools
        .tokio_handle()
        .block_on(state.ports.storage.archive.query_deleted_messages(query))
    {
        combined.extend(deleted);
    }
    state.last_db_read_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
    ingest_and_filter_page(state, acc, peer, topic, combined);
}

fn dispatch_messaging(state: &mut EngineState, cmd: CoreCommand) {
    match cmd {
        CoreCommand::SendTextMessage {
            peer,
            topic,
            text,
            reply_to,
            sound,
        } => handle_send_text(state, peer, topic, text, reply_to, sound),
        CoreCommand::SendMediaMessage {
            peer,
            topic,
            path,
            caption,
            sound,
        } => handle_send_media(state, peer, topic, &path, caption.as_deref(), sound),
        CoreCommand::EditMessage { id, new_text } => handle_edit_message(state, id, new_text),
        CoreCommand::DeleteMessages { ids, peer } => handle_delete_messages(state, &ids, peer),
        CoreCommand::ForwardMessages {
            ids,
            to_peer,
            to_topic,
            attribution,
        } => handle_forward_messages(state, &ids, to_peer, to_topic, attribution),
        CoreCommand::MarkReadLocalOrServer { peer, max_id, mode } => {
            handle_mark_read(state, peer, max_id, mode);
        }
        CoreCommand::SelectBetweenMessages {
            peer,
            topic,
            start_msg,
            end_msg,
        } => handle_select_between(state, peer, topic, start_msg, end_msg),
        CoreCommand::LoadMediaViewer { id } => handle_load_media_viewer(state, id),
        CoreCommand::Search { query, scope_peer } => {
            let started = Instant::now();
            let mut hits = state.timeline.search_loaded(scope_peer, &query, 50);
            if let Some(acc) = state.accounts.active_account()
                && let Ok(indexed) = state.pools.tokio_handle().block_on(
                    state
                        .ports
                        .storage
                        .search
                        .search_substrings(acc, scope_peer, &query, 50),
                )
            {
                for id in indexed {
                    if !hits.contains(&id) {
                        hits.push(id);
                    }
                }
            }
            state.last_search_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
            state.emit_toast(CompactString::from(format!("{} matches", hits.len())));
        }
        CoreCommand::ClearMessageMediaCache { id } => {
            state.downloads.purge_item(id);
            match state
                .pools
                .tokio_handle()
                .block_on(state.ports.media_cache.purge_media(id))
            {
                Ok(()) => {
                    let msg = translate(state.locale(), LangKey::ClearCache);
                    state.emit_toast(CompactString::from(msg));
                }
                Err(err) => state.emit_error(&err),
            }
        }
        _ => {}
    }
}

fn handle_edit_message(
    state: &mut EngineState,
    id: luxurygram_domain::FullMsgId,
    new_text: String,
) {
    if is_receive_only_blocked(state, "edit_message") {
        return;
    }
    let topic = state.active_topic;
    let now = state.ports.clock.now_unix_secs();
    let rpc_text = new_text.clone();
    if let Some(prior) = state.timeline.apply_edit(
        id.peer,
        topic,
        id,
        CompactString::from(new_text),
        SmallVec::new(),
        now,
    ) && state.settings.spy.contains(SpyToggles::SAVE_EDIT_HISTORY)
        && let Some(acc) = state.accounts.active_account()
    {
        state.watcher.record_edit_revision(acc, prior.clone());
        let count = state.revision_counts.entry(id).or_insert(0);
        *count = count.saturating_add(1);
        if let Some(actor) = &state.storage_actor {
            let _ = actor.enqueue(StorageWriteOp::SaveEditedRevision {
                account: acc,
                revision: Box::new(prior),
            });
        }
    }
    if let Some(acc) = state.accounts.active_account()
        && let Err(err) = state
            .pools
            .tokio_handle()
            .block_on(state.ports.transport.edit_message(acc, id, &rpc_text))
    {
        state.emit_error(&err);
    }
}

fn dispatch_settings_and_network(state: &mut EngineState, cmd: CoreCommand) {
    match cmd {
        CoreCommand::SetGhostMode { account, flags } => {
            if let Err(err) = state.ghost.set_flags(account, flags) {
                state.emit_error(&err);
            } else {
                state.settings.ghost = state.ghost.config().clone();
                state.persist_settings();
            }
        }
        CoreCommand::SetStreamerMode(toggle) => {
            state
                .settings
                .spy
                .set(SpyToggles::STREAMER_MODE, toggle.is_enabled());
            state.persist_settings();
        }
        CoreCommand::SetWatchChat {
            peer,
            state: toggle,
        } => {
            if let Some(acc) = state.accounts.active_account() {
                let watch = if toggle.is_enabled() {
                    WatchedDialogState::Watched
                } else {
                    WatchedDialogState::NotWatched
                };
                if let Err(err) = state.watcher.set_watched_dialog(acc, peer, watch) {
                    state.emit_error(&err);
                }
            }
        }
        CoreCommand::SetThemePreset(preset) => {
            state.settings.theme_preset = preset;
            state.persist_settings();
        }
        CoreCommand::SetAppIcon(icon) => {
            state.settings.app_icon = icon;
            state.persist_settings();
        }
        CoreCommand::UpdateSettings(next) => {
            if let Err(err) = next.validate() {
                state.emit_error(&err);
            } else {
                state.ghost.replace_config(next.ghost.clone());
                configure_filters_from_settings(&mut state.filters, &next);
                sync_webapp_proxy(state, &next);
                sync_receive_only_transport(state, &next);
                let remember_all = if next
                    .general
                    .contains(GeneralToggles::REMEMBER_ALL_PLAYBACK_POSITIONS)
                {
                    ToggleState::Enabled
                } else {
                    ToggleState::Disabled
                };
                state.player.set_remember_all(remember_all);
                state.locale_overridden = true;
                state.settings = next;
                state.persist_settings();
            }
        }
        CoreCommand::SetProxy(proxy) => {
            if let Err(err) = proxy.validate() {
                state.emit_error(&err);
            } else {
                state.settings.proxy = proxy.clone();
                let ws_mode = state.settings.ws_transport_mode;
                if let Err(err) = state
                    .pools
                    .tokio_handle()
                    .block_on(state.ports.transport.configure_network(proxy, ws_mode))
                {
                    state.emit_error(&err);
                }
                if let Some(wp) = &state.webapp_proxy {
                    wp.update_config(proxy_to_webapp_config(&state.settings));
                }
                state.persist_settings();
            }
        }
        CoreCommand::SetWsTransportMode(ws_mode) => {
            state.settings.ws_transport_mode = ws_mode;
            let proxy = state.settings.proxy.clone();
            if let Err(err) = state
                .pools
                .tokio_handle()
                .block_on(state.ports.transport.configure_network(proxy, ws_mode))
            {
                state.emit_error(&err);
            }
            state.persist_settings();
        }
        CoreCommand::SetAccountNetworkPower {
            account,
            state: toggle,
        } => handle_account_network_power(state, account, toggle),
        other => dispatch_wave5_command(state, other),
    }
}

fn handle_account_network_power(
    state: &mut EngineState,
    account: luxurygram_domain::AccountId,
    toggle: luxurygram_domain::ToggleState,
) {
    let power = if toggle.is_enabled() {
        AccountNetworkPower::Online
    } else {
        AccountNetworkPower::PoweredOff
    };
    match state.accounts.set_network_power(account, power) {
        Ok(drained) => {
            for action in drained {
                if let QueuedAccountAction::SendText { peer, topic, text } = action {
                    handle_send_text(
                        state,
                        peer,
                        topic,
                        text,
                        None,
                        SendSoundOverride::UseDefault,
                    );
                }
            }
        }
        Err(err) => state.emit_error(&err),
    }
}
