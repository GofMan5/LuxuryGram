#![forbid(unsafe_code)]
//! Integration tests verifying that auth (`SubmitAuthCode`/`SubmitPassword`), messaging
//! (`SendTextMessage` + rekey, `EditMessage`, `DeleteMessages`), and forwarding (`PreserveAuthor`
//! vs `HideAuthor`) route end-to-end through [`luxurygram_domain::TransportPort`].

mod transport_infra;

use std::time::Duration;

use compact_str::CompactString;
use luxurygram_domain::{
    AuthState, CoreCommand, ForwardAttribution, FullMsgId, SendSoundOverride, TopicId,
};

use self::transport_infra::{msg, start_recording_engine};

#[test]
fn core_engine_routes_auth_messaging_and_forwarding_through_transport_port() {
    let (engine, log) = start_recording_engine();
    let snap0 = engine.load_snapshot();
    let chat_peer = snap0.dialogs[0].peer;
    let deleted_msg = snap0.messages[0].id;
    let active_msg = snap0.messages[1].id;

    engine
        .try_send(CoreCommand::SubmitAuthCode {
            code: CompactString::const_new("12345"),
        })
        .expect("code");
    engine
        .try_send(CoreCommand::SubmitPassword {
            password: CompactString::const_new("hunter2"),
        })
        .expect("2fa");
    engine
        .try_send(CoreCommand::SendTextMessage {
            peer: chat_peer,
            topic: TopicId::NONE,
            text: "hello rpc".to_owned(),
            reply_to: None,
            sound: SendSoundOverride::ForceSilent,
        })
        .expect("send");
    let sent_id = FullMsgId::new(chat_peer, msg(5000));
    engine
        .try_send(CoreCommand::EditMessage {
            id: sent_id,
            new_text: "edited rpc".to_owned(),
        })
        .expect("edit");
    engine
        .try_send(CoreCommand::ForwardMessages {
            ids: vec![active_msg],
            to_peer: chat_peer,
            to_topic: TopicId::NONE,
            attribution: ForwardAttribution::PreserveAuthor,
        })
        .expect("forward native");
    engine
        .try_send(CoreCommand::ForwardMessages {
            ids: vec![deleted_msg],
            to_peer: chat_peer,
            to_topic: TopicId::NONE,
            attribution: ForwardAttribution::HideAuthor,
        })
        .expect("forward reupload");
    engine
        .try_send(CoreCommand::DeleteMessages {
            ids: vec![sent_id],
            peer: chat_peer,
        })
        .expect("delete");

    let handles = engine.handles();
    let mut authorized = false;
    for _ in 0..50 {
        let _ = handles.event_rx.recv_timeout(Duration::from_millis(40));
        let cur = engine.load_snapshot();
        if matches!(cur.auth, AuthState::Authorized { .. })
            && log
                .calls
                .lock()
                .iter()
                .any(|c| c.starts_with("delete_messages:"))
        {
            authorized = true;
            break;
        }
    }
    assert!(authorized, "engine must finish auth and all messaging RPCs");

    let calls = log.calls.lock().clone();
    assert_recorded_rpcs(&calls);
    engine.shutdown();
}

fn assert_recorded_rpcs(calls: &[String]) {
    assert!(
        calls.iter().any(|c| c == "verify_auth_code:12345"),
        "SubmitAuthCode wired: {calls:?}"
    );
    assert!(
        calls.iter().any(|c| c == "verify_2fa_password"),
        "SubmitPassword wired: {calls:?}"
    );
    assert!(
        calls.iter().any(|c| c == "fetch_account_profile:900001"),
        "Authorized loads profile: {calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|c| c == "send_text_message:hello rpc:ForceSilent"),
        "SendTextMessage wired: {calls:?}"
    );
    assert!(
        calls.iter().any(|c| c == "edit_message:5000:edited rpc"),
        "EditMessage rekeys and edits server ID: {calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|c| c == "forward_messages:1:PreserveAuthor"),
        "PreserveAuthor forwards natively: {calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|c| c.starts_with("send_text_message:Deleted note preserved by Anti-Recall:")),
        "HideAuthor routes re-upload through send_text_message: {calls:?}"
    );
    assert!(
        calls.iter().any(|c| c == "delete_messages:1"),
        "DeleteMessages wired: {calls:?}"
    );
}
