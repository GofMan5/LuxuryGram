//! Strongly typed localization keys across core Telegram and `LuxuryGram` UI surfaces.

use serde::{Deserialize, Serialize};

macro_rules! define_lang_keys {
    (
        $(
            group $group_fn:ident {
                $(
                    #[doc = $doc:literal]
                    $variant:ident => $wire:literal
                ),+ $(,)?
            }
        ),+ $(,)?
    ) => {
        /// Typed key identifying a localizable UI string in `LuxuryGram`.
        #[non_exhaustive]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub enum LangKey {
            $(
                $(
                    #[doc = $doc]
                    $variant,
                )+
            )+
        }

        impl LangKey {
            /// Total number of localization keys compiled into this crate.
            pub const COUNT: usize = 0_usize $( + {
                const fn group_count() -> usize {
                    let mut n = 0_usize;
                    $(
                        let _ = stringify!($variant);
                        n += 1;
                    )+
                    n
                }
                group_count()
            } )+;

            /// Complete ordered slice of every [`LangKey`] variant.
            pub const ALL: &'static [Self] = &[
                $(
                    $(
                        Self::$variant,
                    )+
                )+
            ];

            /// Canonical Telegram / `LuxuryGram` wire key name (for overrides & diagnostics).
            pub const fn wire_key(self) -> &'static str {
                $(
                    if let Some(wire) = $group_fn::wire(self) {
                        return wire;
                    }
                )+
                unreachable!()
            }

            pub(crate) const fn index(self) -> usize {
                let mut offset = 0_usize;
                $(
                    if let Some(local) = $group_fn::local_index(self) {
                        return offset + local;
                    }
                    offset += $group_fn::LEN;
                )+
                let _ = offset;
                unreachable!()
            }
        }

        $(
            mod $group_fn {
                use super::LangKey;

                pub(super) const LEN: usize = {
                    let mut n = 0_usize;
                    $(
                        let _ = stringify!($variant);
                        n += 1;
                    )+
                    n
                };

                pub(super) const fn wire(key: LangKey) -> Option<&'static str> {
                    match key {
                        $(
                            LangKey::$variant => Some($wire),
                        )+
                        _ => None,
                    }
                }

                pub(super) const fn local_index(key: LangKey) -> Option<usize> {
                    let mut idx = 0_usize;
                    $(
                        if matches!(key, LangKey::$variant) {
                            return Some(idx);
                        }
                        idx += 1;
                    )+
                    let _ = idx;
                    None
                }
            }
        )+
    };
}

define_lang_keys! {
    group app_shell_palette_telemetry {
        /// Product display name (`LuxuryGram`).
        AppName => "luxury_AppName",
        /// Product description shown under `LuxuryGram` settings.
        AppTagline => "luxury_SettingsDescription",
        /// Startup splash status: interface loading.
        StartupInterface => "luxury_StartupInterface",
        /// Startup splash status: window setup.
        StartupWindow => "luxury_StartupWindow",
        /// Startup splash status: opening accounts.
        StartupAccounts => "luxury_StartupAccounts",
        /// Startup splash status: almost ready.
        StartupShowing => "luxury_StartupShowing",
        /// Custom titlebar search button placeholder.
        TitlebarSearchPlaceholder => "luxury_TitlebarSearchPlaceholder",
        /// Custom titlebar connection badge when online.
        TitlebarConnected => "luxury_TitlebarConnected",
        /// Custom titlebar connection badge while reconnecting.
        TitlebarConnecting => "luxury_TitlebarConnecting",
        /// Compact Ghost Mode titlebar status pill.
        TitlebarGhostBadge => "luxury_TitlebarGhostBadge",
        /// Compact Streamer Mode titlebar status pill.
        TitlebarStreamerBadge => "luxury_TitlebarStreamerBadge",
        /// Command Palette (`Ctrl+K`) search prompt placeholder.
        CommandPalettePlaceholder => "luxury_CommandPalettePlaceholder",
        /// Empty state in Command Palette when no command or peer matches.
        CommandPaletteNoMatches => "luxury_CommandPaletteNoMatches",
        /// Command Palette action: toggle Ghost Mode.
        CommandPaletteToggleGhost => "luxury_CommandPaletteToggleGhost",
        /// Command Palette action: toggle Streamer Mode.
        CommandPaletteToggleStreamer => "luxury_CommandPaletteToggleStreamer",
        /// Command Palette action: mark all chats as read.
        CommandPaletteMarkAllRead => "luxury_CommandPaletteMarkAllRead",
        /// Command Palette action: open `LuxuryGram` Control Center.
        CommandPaletteOpenControlCenter => "luxury_CommandPaletteOpenControlCenter",
        /// Command Palette action: cycle active theme preset.
        CommandPaletteSwitchTheme => "luxury_CommandPaletteSwitchTheme",
        /// Command Palette action: switch active account.
        CommandPaletteSwitchAccount => "luxury_CommandPaletteSwitchAccount",
        /// Command Palette action: toggle Performance Telemetry HUD.
        CommandPaletteOpenTelemetryHud => "luxury_CommandPaletteOpenTelemetryHud",
        /// Telemetry HUD (`Ctrl+Shift+P`) panel title.
        TelemetryHudTitle => "luxury_TelemetryHudTitle",
        /// Telemetry HUD label for GPUI frame duration.
        TelemetryFrameTimeLabel => "luxury_TelemetryFrameTimeLabel",
        /// Telemetry HUD label for rendered vs. total virtualized rows.
        TelemetryVisibleRowsLabel => "luxury_TelemetryVisibleRowsLabel",
        /// Telemetry HUD label for `MTProto` packet rate.
        TelemetryNetworkRateLabel => "luxury_TelemetryNetworkRateLabel",
        /// Telemetry HUD label for Tokio/Rayon worker queue depth.
        TelemetryWorkerQueueLabel => "luxury_TelemetryWorkerQueueLabel",
        /// Telemetry HUD label for storage p99 read latency.
        TelemetryStorageLatencyLabel => "luxury_TelemetryStorageLatencyLabel",
        /// Telemetry HUD label for process resident memory.
        TelemetryMemoryUsageLabel => "luxury_TelemetryMemoryUsageLabel",
        /// Generic OK dialog button.
        ActionOk => "lng_box_ok",
        /// Generic Done dialog button.
        ActionDone => "lng_box_done",
        /// Generic Yes confirmation button.
        ActionYes => "lng_box_yes",
        /// Generic No confirmation button.
        ActionNo => "lng_box_no",
        /// Generic Cancel dialog button.
        ActionCancel => "lng_box_cancel",
        /// Generic Apply button.
        ActionApply => "lng_settings_apply",
        /// Generic Save button.
        ActionSave => "lng_settings_save",
        /// Generic Clear button.
        ActionClear => "luxury_WatcherClearAction",
        /// Generic Reset button.
        ActionReset => "luxury_BoxActionReset",
        /// Generic Copy action.
        ActionCopy => "lng_mediaview_copy",
        /// Generic Refresh action.
        ActionRefresh => "luxury_OnlineHistoryRefresh",
        /// Search results list accessible label.
        SearchResultsList => "luxury_SearchResultsList",
        /// Search empty-results message.
        SearchNoResults => "lng_search_no_results",
    },

    group auth_onboarding_accounts {
        /// Onboarding welcome headline.
        AuthWelcomeTitle => "luxury_AuthWelcomeTitle",
        /// Onboarding welcome subtitle.
        AuthWelcomeSubtitle => "lng_intro_about",
        /// QR code login card title.
        AuthQrTitle => "lng_intro_qr_title",
        /// QR code login step 1 instruction.
        AuthQrStep1 => "lng_intro_qr_step1",
        /// QR code login step 2 instruction.
        AuthQrStep2 => "lng_intro_qr_step2",
        /// QR code login step 3 instruction.
        AuthQrStep3 => "lng_intro_qr_step3",
        /// Button to switch from QR onboarding to phone number login.
        AuthQrUsePhone => "lng_intro_qr_phone",
        /// Button to sign in using passkey.
        AuthQrUsePasskey => "lng_intro_qr_passkey",
        /// Onboarding Next step button.
        AuthNext => "lng_intro_next",
        /// Onboarding Submit button.
        AuthSubmit => "lng_intro_submit",
        /// Onboarding Sign Up finish button.
        AuthSignUp => "lng_intro_finish",
        /// Phone/login OTP code input placeholder.
        AuthCodePlaceholder => "lng_code_ph",
        /// OTP verification prompt description.
        AuthCodeDescription => "lng_code_desc",
        /// Action link to request verification code via SMS.
        AuthCodeViaSms => "lng_code_no_telegram",
        /// Cloud 2FA password step title.
        AuthPasswordTitle => "lng_signin_title",
        /// Cloud 2FA password step description.
        AuthPasswordDescription => "lng_signin_desc",
        /// Cloud 2FA password input placeholder.
        AuthPasswordPlaceholder => "lng_signin_password",
        /// Cloud 2FA password recovery link.
        AuthPasswordForgot => "lng_signin_recover",
        /// Cloud 2FA wrong password error.
        AuthWrongPassword => "lng_signin_bad_password",
        /// Wrong OTP code error.
        AuthWrongCode => "lng_signin_wrong_code",
        /// Generic flood-wait retry notice.
        AuthFloodError => "lng_flood_error",
        /// Profile sign-up step title.
        AuthSignUpTitle => "lng_signup_title",
        /// Sign-up first name field placeholder.
        AuthSignUpFirstName => "lng_signup_firstname",
        /// Sign-up last name field placeholder.
        AuthSignUpLastName => "lng_signup_lastname",
        /// Local passcode settings title.
        PasscodeTitle => "lng_passcode_create",
        /// Lock-screen passcode prompt.
        PasscodeEnterPrompt => "lng_passcode_enter",
        /// Lock-screen wrong passcode error.
        PasscodeWrong => "lng_passcode_wrong",
        /// Lock-screen subtitle text.
        PasscodeUnlockAbout => "lng_passcode_unlock_about",
        /// Toggle to reveal accounts drawer.
        AccountShow => "luxury_ShowAccounts",
        /// Toggle to collapse accounts drawer.
        AccountHide => "luxury_HideAccounts",
        /// Action to authorize an additional Telegram account.
        AccountAdd => "lng_menu_add_account",
        /// Context menu item to switch active account.
        AccountSwitch => "lng_menu_activate",
        /// Action to power off an individual account's network session.
        AccountTurnOff => "luxury_AccountTurnOff",
        /// Action to power an offlined account back on.
        AccountTurnOn => "luxury_AccountTurnOn",
        /// Status banner shown on a powered-off account.
        AccountTurnedOff => "luxury_AccountTurnedOff",
        /// Inline muted pill label next to a powered-off account.
        AccountTurnedOffLabel => "luxury_AccountTurnedOffLabel",
    },

    group chats_messages_composer_media {
        /// Navigation menu: Settings.
        MenuSettings => "lng_menu_settings",
        /// Navigation menu: Contacts.
        MenuContacts => "lng_menu_contacts",
        /// Navigation menu: Calls.
        MenuCalls => "lng_menu_calls",
        /// Saved Messages dialog title.
        MenuSavedMessages => "lng_saved_messages",
        /// Navigation menu: My Profile.
        MenuMyProfile => "lng_menu_my_profile",
        /// Navigation menu: My Groups.
        MenuMyGroups => "lng_menu_my_groups",
        /// Navigation menu: My Channels.
        MenuMyChannels => "lng_menu_my_channels",
        /// Navigation menu: My Stories.
        MenuMyStories => "lng_menu_my_stories",
        /// Navigation menu: Night Mode switch.
        MenuNightMode => "lng_menu_night_mode",
        /// Navigation menu: About dialog.
        MenuAbout => "lng_menu_about",
        /// Folder setting: hide the default All Chats tab.
        FolderHideAllChats => "luxury_HideAllChats",
        /// Settings header for chat folders.
        ChatFoldersHeader => "luxury_ChatFoldersHeader",
        /// Empty dialog list message.
        ChatNoChats => "lng_no_chats",
        /// Empty folder message.
        ChatNoChatsInFolder => "lng_no_chats_filter",
        /// Chat context action: Pin dialog.
        ChatPin => "lng_context_pin_to_top",
        /// Chat context action: Unpin dialog.
        ChatUnpin => "lng_context_unpin_from_top",
        /// Chat context action: Mute notifications.
        ChatMute => "lng_context_mute",
        /// Chat context action: Unmute notifications.
        ChatUnmute => "lng_context_unmute",
        /// Chat context action: Mark read.
        ChatMarkRead => "lng_context_mark_read",
        /// Chat context action: Mark unread.
        ChatMarkUnread => "lng_context_mark_unread",
        /// Bulk action: Mark all chats read.
        ChatMarkAllRead => "lng_context_mark_read_all",
        /// Chat header action: Jump to first message.
        ChatJumpToBeginning => "luxury_JumpToBeginning",
        /// Context action: Copy peer or message ID.
        ChatCopyId => "luxury_ContextCopyID",
        /// Toast after copying an ID to clipboard.
        ChatIdCopied => "luxury_IDCopiedToast",
        /// Setting: display peer ID in profiles and chat headers.
        ChatShowPeerId => "luxury_SettingsShowID",
        /// Error toast when user ID lookup fails.
        ChatUserNotFound => "luxury_UserNotFoundMessage",
        /// Error toast when chat ID lookup fails.
        ChatNotFound => "luxury_ChatNotFoundMessage",
        /// Default edited marker badge on timeline messages.
        MessageEditedBadge => "lng_edited",
        /// Placeholder title for a deleted message row.
        MessageDeletedLabel => "lng_deleted_message",
        /// Placeholder display name for deleted accounts.
        MessageDeletedAccount => "lng_deleted",
        /// Context action: hide message locally from feed.
        MessageContextHide => "luxury_ContextHideMessage",
        /// Multi-select action: select range between two messages.
        MessageContextSelectBetween => "luxury_ContextSelectBetween",
        /// Bot inline-button context action: copy callback payload.
        MessageContextCopyCallbackData => "luxury_ContextCopyCallbackData",
        /// Context action: re-send selected message verbatim.
        MessageRepeat => "luxury_RepeatMessage",
        /// Context action: clear local unread state without notifying server.
        MessageReadLocal => "luxury_LReadMessages",
        /// Context action: send server read receipt immediately.
        MessageReadServer => "luxury_SReadMessages",
        /// Context action: mark read up to this message.
        MessageReadUntil => "luxury_ReadUntilMenuText",
        /// Context action: dismiss/burn expiring self-destructing media locally.
        MessageExpireBurn => "luxury_ExpireMediaContextMenuText",
        /// Banner when plain forwarding is blocked by chat rules.
        MessageUnforwardable => "luxury_UnforwardableContextMenuText",
        /// Setting: include seconds in message timestamps.
        MessageShowSeconds => "luxury_SettingsShowMessageSeconds",
        /// Setting: include seconds in user last-seen status.
        MessageShowLastSeenSeconds => "luxury_SettingsShowLastSeenSeconds",
        /// Message details inspector section title.
        MessageDetailsTitle => "luxury_MessageDetailsPC",
        /// Message details field: ID.
        MessageDetailsId => "luxury_MessageDetailsIdPC",
        /// Message details field: Date.
        MessageDetailsDate => "luxury_MessageDetailsDatePC",
        /// Message details field: Edit Date.
        MessageDetailsEditDate => "luxury_MessageDetailsEditedDatePC",
        /// Message details field: Forward Date.
        MessageDetailsForwardDate => "luxury_MessageDetailsForwardedDatePC",
        /// Message details field: Views.
        MessageDetailsViews => "luxury_MessageDetailsViewsPC",
        /// Message details field: Shares.
        MessageDetailsShares => "luxury_MessageDetailsSharesPC",
        /// Message details field: File Size.
        MessageDetailsFileSize => "luxury_MessageDetailsFileSizePC",
        /// Message details field: File Name.
        MessageDetailsFileName => "luxury_MessageDetailsFileNamePC",
        /// Message details field: Media Resolution.
        MessageDetailsResolution => "luxury_MessageDetailsResolutionPC",
        /// Message details field: MIME Type.
        MessageDetailsMimeType => "luxury_MessageDetailsMimeTypePC",
        /// Message details field: Datacenter.
        MessageDetailsDatacenter => "luxury_MessageDetailsDatacenterPC",
        /// Composer primary Send button.
        ComposerSend => "lng_send_button",
        /// Composer Schedule message action.
        ComposerSchedule => "lng_schedule_button",
        /// Composer override action: send with notification sound.
        ComposerSendWithSound => "luxury_SendWithSound",
        /// Composer action: convert image/media and send as sticker.
        ComposerSendAsSticker => "luxury_SendAsSticker",
        /// Scheduled messages section title.
        ComposerScheduledMessages => "lng_scheduled_messages",
        /// Settings section: Send Confirmations.
        ComposerConfirmationsTitle => "luxury_ConfirmationsTitle",
        /// Send confirmation dialog for stickers.
        ComposerConfirmSticker => "luxury_ConfirmationSticker",
        /// Send confirmation dialog for GIFs.
        ComposerConfirmGif => "luxury_ConfirmationGIF",
        /// Send confirmation dialog for voice messages.
        ComposerConfirmVoice => "luxury_ConfirmationVoice",
        /// Send confirmation dialog for round video notes.
        ComposerConfirmRound => "luxury_ConfirmationRound",
        /// Expanded audio player title.
        PlayerNowPlaying => "luxury_PlayerTitle",
        /// Button to open the expanded media player.
        PlayerExpand => "luxury_PlayerExpand",
        /// Audio player action: save track cover art.
        PlayerSaveCover => "luxury_PlayerSaveCover",
        /// Audio player error when saving cover art fails.
        PlayerSaveCoverFailed => "luxury_PlayerSaveCoverFailed",
        /// Audio player action: open track cover in lightbox.
        PlayerOpenCover => "luxury_PlayerOpenCover",
        /// Setting: persist playback position for every audio/video item.
        RememberAllPlaybackPositions => "luxury_RememberAllPlaybackPositions",
        /// Setting: remove server cap on recent stickers locally.
        StickersUnlimitedRecent => "luxury_SettingsUnlimitedRecentStickers",
        /// Setting: remove server cap on favorite stickers locally.
        StickersUnlimitedFaved => "luxury_SettingsUnlimitedFavedStickers",
        /// Context action: pin favorite sticker to front of picker.
        StickersMoveToFront => "luxury_StickersMoveToFront",
    },

    group control_center_and_ghost {
        /// Top-level Control Center / `LuxuryGram` Preferences title.
        ControlCenterTitle => "luxury_LuxuryPreferences",
        /// Settings category: General.
        CategoryGeneral => "luxury_CategoryGeneral",
        /// Settings category: Appearance.
        CategoryAppearance => "luxury_CategoryAppearance",
        /// Settings category: Chats.
        CategoryChats => "luxury_CategoryChats",
        /// Settings category: Filters.
        CategoryFilters => "luxury_CategoryFilters",
        /// Settings category: Other.
        CategoryOther => "luxury_CategoryOther",
        /// Button to reset all `LuxuryGram` preferences.
        ResetSettings => "luxury_ResetSettings",
        /// Confirmation modal body for resetting all `LuxuryGram` preferences.
        ResetSettingsConfirmation => "luxury_ResetSettingsConfirmation",
        /// Action to reset interface scale to 100% and restart.
        ResetScaleAndRestart => "luxury_ResetScaleAndRestart",
        /// Ghost Mode master toggle label.
        GhostModeToggle => "luxury_GhostModeToggle",
        /// Tray/menu action to enable Ghost Mode.
        GhostModeEnable => "luxury_EnableGhostModeTray",
        /// Tray/menu action to disable Ghost Mode.
        GhostModeDisable => "luxury_DisableGhostModeTray",
        /// Control Center Ghost section header.
        GhostEssentialsHeader => "luxury_GhostEssentialsHeader",
        /// Ghost option: suppress outgoing read receipts for messages.
        GhostDontReadMessages => "luxury_DontReadMessages",
        /// Ghost option: suppress story view receipts.
        GhostDontReadStories => "luxury_DontReadStories",
        /// Ghost option: suppress online presence updates.
        GhostDontSendOnline => "luxury_DontSendOnlinePackets",
        /// Ghost option: suppress typing and upload progress actions.
        GhostDontSendTyping => "luxury_DontSendUploadProgress",
        /// Ghost option: dispatch offline packet immediately after online activity.
        GhostGoOfflineAutomatically => "luxury_SendOfflinePacketAfterOnline",
        /// Ghost option: mark message read when interacting via send or reaction.
        GhostReadOnInteract => "luxury_MarkReadAfterAction",
        /// Description of Read on Interact option.
        GhostReadOnInteractDesc => "luxury_MarkReadAfterActionDescription",
        /// Ghost option: queue outgoing messages ~12s silently to avoid online state.
        GhostScheduleMessages => "luxury_UseScheduledMessages",
        /// Description of Schedule Messages in Ghost Mode.
        GhostScheduleMessagesDesc => "luxury_UseScheduledMessagesDescription",
        /// Ghost option: send outgoing messages silently mode selector.
        GhostSendWithoutSound => "luxury_SendWithoutSoundByDefault",
        /// Send without sound mode: Never.
        GhostSendWithoutSoundNever => "luxury_SendWithoutSoundByDefaultNever",
        /// Send without sound mode: When using Ghost Mode.
        GhostSendWithoutSoundInGhost => "luxury_SendWithoutSoundByDefaultInGhostMode",
        /// Send without sound mode: Always.
        GhostSendWithoutSoundAlways => "luxury_SendWithoutSoundByDefaultAlways",
        /// Setting: warn before opening stories when Ghost Mode is off.
        GhostStoryAlertToggle => "luxury_SuggestGhostModeBeforeViewingStory",
        /// Story Ghost Mode confirmation modal text.
        GhostStoryAlertQuestion => "luxury_SuggestGhostModeStoryText",
        /// Accessibility text explaining Shift-click option locking in Ghost Mode.
        GhostOptionLocked => "luxury_GhostModeOptionLocked",
        /// Toggle for sharing Ghost settings across all accounts.
        GhostGlobalSettings => "luxury_GhostModeGlobalSettings",
        /// Launch/menu shortcut to open client directly in Ghost Mode.
        GhostEnterWithShortcut => "luxury_GhostModeShortcut",
    },

    group anti_recall_and_watcher {
        /// Spy essentials section header in settings.
        SpyEssentialsHeader => "luxury_SpyEssentialsHeader",
        /// Setting: preserve deleted messages in local encrypted storage.
        SaveDeletedMessages => "luxury_SaveDeletedMessages",
        /// Setting: keep recording deleted messages while locked behind passcode.
        SaveDeletedWhenLocked => "luxury_SaveDeletedMessagesEvenWhenLocked",
        /// Setting: capture message edit revision history locally.
        SaveEditsHistory => "luxury_SaveMessagesHistory",
        /// Setting: also archive messages in bot conversations.
        SaveInBotDialogs => "luxury_MessageSavingSaveForBots",
        /// Custom text setting for the deleted message indicator badge.
        DeletedMarkText => "luxury_DeletedMarkText",
        /// Custom text setting for the edited message indicator badge.
        EditedMarkText => "luxury_EditedMarkText",
        /// Setting: render compact icons instead of text badges for deleted/edited marks.
        ReplaceMarksWithIcons => "luxury_ReplaceMarksWithIcons",
        /// Setting: display preserved deleted messages semi-transparently.
        TranslucentDeletedMessages => "luxury_SemiTransparentDeletedMessages",
        /// Chat context/menu action: inspect deleted messages archive.
        ViewDeletedMenu => "luxury_ViewDeletedMenuText",
        /// Chat action: wipe archived deleted messages for current chat.
        ClearDeletedMenu => "luxury_ClearDeletedMenuText",
        /// Confirmation dialog for clearing deleted messages in a chat.
        ClearDeletedConfirm => "luxury_ClearDeletedMessagesText",
        /// Empty state title in Deleted History inspector.
        DeletedHistoryEmptyTitle => "luxury_DeletedHistoryEmptyTitle",
        /// Context action: view edit revision timeline for a message.
        EditsHistoryMenu => "luxury_EditsHistoryMenuText",
        /// Empty state title in Edits History inspector.
        EditsHistoryEmptyTitle => "luxury_EditsHistoryEmptyTitle",
        /// Watcher section title.
        WatcherTitle => "luxury_OnlineHistoryTitle",
        /// Setting: record peer online/offline sessions and profile events.
        WatcherTrackOnline => "luxury_TrackOnlineHistory",
        /// Setting: keep recording Watcher events while passcode-locked.
        WatcherTrackOnlineWhenLocked => "luxury_TrackOnlineEvenWhenLocked",
        /// Watcher tab: online/offline sessions.
        WatcherSessionsTab => "luxury_OnlineHistorySessions",
        /// Watcher tab: profile/message/gift events.
        WatcherEventsTab => "luxury_OnlineHistoryEvents",
        /// Watcher filter pill: All records.
        WatcherFilterAll => "luxury_OnlineHistorySortAll",
        /// Watcher sort pill: Newest first.
        WatcherSortNewest => "luxury_OnlineHistorySortNewest",
        /// Watcher sort pill: Oldest first.
        WatcherSortOldest => "luxury_OnlineHistorySortOldest",
        /// Watcher sort pill: Longest session duration.
        WatcherSortLongest => "luxury_OnlineHistorySortLongest",
        /// Watcher status for an open ongoing online session.
        WatcherOnlineNow => "luxury_OnlineHistoryOpen",
        /// Watcher note when session logout time was not observed.
        WatcherEndUnobserved => "luxury_WatcherEndUnobserved",
        /// Empty state for Watcher sessions tab.
        WatcherSessionsEmpty => "luxury_OnlineHistorySessionsEmpty",
        /// Empty state for Watcher events tab.
        WatcherEventsEmpty => "luxury_OnlineHistoryEventsEmpty",
        /// Chat menu action: erase Watcher history for current peer.
        WatcherClearData => "luxury_ClearOnlineHistoryMenuText",
        /// Confirmation prompt before wiping Watcher data for a chat.
        WatcherClearConfirm => "luxury_ClearOnlineHistoryText",
        /// Checkbox option to also purge downloaded Watched Media files.
        WatcherClearKeptFilesAlso => "luxury_WatcherClearKeptFilesAlso",
        /// Chat menu toggle to automatically download & preserve incoming media.
        WatcherWatchMedia => "luxury_WatchChat",
        /// Chat menu toggle to stop watching media in current chat.
        WatcherStopWatchingMedia => "luxury_WatchChatStop",
        /// Watched chats settings section header.
        WatcherWatchedChatsHeader => "luxury_WatchChatsHeader",
        /// Action to open saved Watched Media file in explorer/viewer.
        WatcherShowSavedMedia => "luxury_WatchShowSavedMedia",
        /// Hint clarifying Watcher only records observed presence gaps.
        WatcherTrackingHint => "luxury_WatcherTrackingHint",
        /// Banner shown when Watcher recording is paused under local lock.
        WatcherTrackingPaused => "luxury_WatcherTrackingPaused",
    },

    group filters_forwarding_shot_translator_funstat {
        /// Regex message filters section title.
        FiltersTitle => "luxury_RegexFilters",
        /// Master toggle for regex message filters.
        FiltersEnable => "luxury_RegexFiltersEnable",
        /// Shared regex filters group label.
        FiltersShared => "luxury_RegexFiltersShared",
        /// Per-chat excluded filters group label.
        FiltersExcluded => "luxury_RegexFiltersExcluded",
        /// Setting: hide messages from Telegram-blocked users.
        FiltersHideFromBlocked => "luxury_FiltersHideFromBlocked",
        /// Button to add a new regex filter rule.
        FiltersAdd => "luxury_RegexFiltersAdd",
        /// Modal title when editing a regex filter rule.
        FiltersEdit => "luxury_RegexFiltersEdit",
        /// Text input placeholder for a regex pattern.
        FiltersPlaceholder => "luxury_RegexFiltersPlaceholder",
        /// Checkbox: compile regex case-insensitively.
        FiltersCaseInsensitive => "luxury_CaseInsensitiveExpression",
        /// Checkbox: invert regex match result.
        FiltersReversed => "luxury_ReversedExpression",
        /// Validation error for malformed regex pattern.
        FiltersRegexError => "luxury_RegexFiltersAddError",
        /// Validation error for oversized regex pattern.
        FiltersPatternTooLong => "luxury_RegexFiltersPatternTooLong",
        /// Empty state for regex filters list.
        FiltersListEmpty => "luxury_RegexFiltersListEmpty",
        /// Menu toggle: reveal filtered messages in chat.
        FiltersShowFiltered => "luxury_ShowFilteredMessagesMenuText",
        /// Menu toggle: re-hide filtered messages in chat.
        FiltersHideFiltered => "luxury_HideFilteredMessagesMenuText",
        /// Filter backup menu: paste JSON/list from clipboard.
        FiltersImportClipboard => "luxury_FiltersImportClipboard",
        /// Filter backup menu: copy exported rules to clipboard.
        FiltersExportClipboard => "luxury_FiltersExportClipboard",
        /// Confirmation prompt before clearing all regex filters.
        FiltersClearConfirm => "luxury_FiltersClearPopupText",
        /// Toggle: normalize or filter excessive Zalgo combining marks.
        FilterZalgo => "luxury_FilterZalgo",
        /// Shadow Ban section title.
        ShadowBanTitle => "luxury_FiltersShadowBan",
        /// Quick action to shadow-ban a sender locally.
        ShadowBanAction => "luxury_FiltersQuickShadowBan",
        /// Quick action to remove local shadow-ban from a sender.
        UnshadowBanAction => "luxury_FiltersQuickUnshadowBan",
        /// Toast confirming sender messages are now hidden locally.
        ShadowBanEnabledToast => "luxury_ShadowBanEnabled",
        /// Toast confirming sender messages are visible again.
        ShadowBanDisabledToast => "luxury_ShadowBanDisabled",
        /// List header for locally hidden/shadow-banned senders.
        ShadowBanListHeader => "luxury_ShadowBanListHeader",
        /// Custom forwarding modal/popover title.
        ForwardOptions => "luxury_ForwardOptions",
        /// Context menu item opening intelligent forward variants.
        ForwardVariants => "luxury_ForwardVariantsMenuText",
        /// Quick action: forward directly to Saved Messages.
        ForwardToSaved => "luxury_ForwardToSaved",
        /// Forward toggle: strip sender attribution.
        ForwardWithoutAuthor => "luxury_CompactSelectionHideAuthor",
        /// Forward toggle: strip media captions.
        ForwardWithoutCaption => "luxury_CompactSelectionHideCaption",
        /// Setting: compact icon-only multi-selection action bar.
        ForwardCompactToolbar => "luxury_CompactSelectionToolbar",
        /// Forward worker progress state: sending batch.
        ForwardStatusForwarding => "luxury_LuxuryForwardStatusForwarding",
        /// Forward worker progress state: downloading protected media.
        ForwardStatusLoadingMedia => "luxury_LuxuryForwardStatusLoadingMedia",
        /// Forward worker progress state: finished.
        ForwardStatusFinished => "luxury_LuxuryForwardStatusFinished",
        /// Setting & action label for Message Shot rendering.
        MessageShotTitle => "luxury_SettingsShowMessageShot",
        /// Compact topbar action button label for Message Shot.
        MessageShotTopBar => "luxury_MessageShotTopBarText",
        /// Message Shot modal action: Copy PNG to clipboard.
        MessageShotCopy => "luxury_MessageShotCopy",
        /// Toast when Message Shot image is copied.
        MessageShotCopied => "luxury_MessageShotCopied",
        /// Message Shot modal action: Save PNG to file.
        MessageShotSave => "luxury_MessageShotSave",
        /// Toast when saving Message Shot PNG fails.
        MessageShotSaveFailed => "luxury_MessageShotSaveFailed",
        /// Message Shot toggle: anonymize author names and avatars.
        MessageShotAnonymous => "luxury_MessageShotAnonymous",
        /// Setting: enable inline message translation.
        TranslatorEnable => "luxury_TranslateMessages",
        /// Setting: choose translation engine provider.
        TranslatorProvider => "luxury_TranslationProvider",
        /// `FunStat` section title.
        FunStatTitle => "luxury_FunStatTitle",
        /// Setting: display `FunStat` profile summary card below ID/DC.
        FunStatEnable => "luxury_FunStatEnable",
        /// `FunStat` JWT API key field label.
        FunStatApiKey => "luxury_FunStatApiKey",
        /// Action button to verify `FunStat` JWT key.
        FunStatTestKey => "luxury_FunStatTestKey",
        /// Verification toast when `FunStat` key succeeds.
        FunStatTestOk => "luxury_FunStatTestOk",
        /// Error banner when `FunStat` JWT key is rejected.
        FunStatErrorAuth => "luxury_FunStatErrorAuth",
        /// `FunStat` paid global message search action label.
        FunStatGlobalSearch => "luxury_FunStatGlobalSearch",
        /// Balance badge before first refresh.
        FunStatBalanceUnknown => "luxury_FunStatBalanceUnknown",
        /// Action to clear cached `FunStat` API responses.
        FunStatClearCache => "luxury_FunStatClearCache",
    },

    group network_storage_privacy_updates {
        /// Settings section header: Network.
        NetworkHeader => "luxury_NetworkHeader",
        /// Setting: `MTProto` WebSocket transport policy.
        WebSocketTransport => "luxury_WebSocketTransport",
        /// WebSocket transport option: Off.
        WebSocketOff => "luxury_WebSocketTransportOff",
        /// WebSocket transport option: Automatic fallback.
        WebSocketAuto => "luxury_WebSocketTransportAuto",
        /// WebSocket transport option: Always via WebSocket.
        WebSocketAlways => "luxury_WebSocketTransportAlways",
        /// Description explaining WebSocket fallback and proxy exclusivity.
        WebSocketDescription => "luxury_WebSocketTransportDescription",
        /// Live status line when WebSocket transport is turned off.
        WebSocketStatusOff => "luxury_WebSocketStatusOff",
        /// Live status line when a proxy disables WebSocket fallback.
        WebSocketStatusProxy => "luxury_WebSocketStatusProxy",
        /// Live status line while establishing WebSocket handshake.
        WebSocketStatusConnecting => "luxury_WebSocketStatusConnecting",
        /// Live status line when connected over encrypted WebSocket.
        WebSocketStatusActive => "luxury_WebSocketStatusActive",
        /// Action/dialog title to inspect WebSocket connection log.
        WebSocketLog => "luxury_WebSocketLog",
        /// Setting: route Mini Apps & webviews via proxy or DPI bypass.
        WebAppProxyBypass => "luxury_WebAppProxyBypass",
        /// Proxy setup modal title.
        ProxyEnableTitle => "lng_proxy_box_title",
        /// Proxy action button: Connect Proxy.
        ProxyConnectButton => "lng_proxy_box_table_button",
        /// Proxy latency probe indicator.
        ProxyChecking => "lng_proxy_box_table_checking",
        /// Toggle: route `VoIP` calls through active SOCKS5 proxy.
        ProxyUseForCalls => "lng_proxy_use_for_calls",
        /// Security warning when connecting a web-based proxy.
        ProxyWebWarning => "luxury_ProxyWebWarning",
        /// Setting: double DC media workers and concurrent file requests.
        NetworkSpeedBoost => "luxury_NetworkSpeedBoost",
        /// Explanation and `FloodWait` caution for Network Speed Boost.
        NetworkSpeedBoostDescription => "luxury_NetworkSpeedBoostDescription",
        /// Local storage management section title.
        LocalStorageTitle => "lng_local_storage_title",
        /// Category label for cached media files.
        LocalStorageMediaCache => "lng_local_storage_media",
        /// Empty state when local cache is clean.
        LocalStorageEmpty => "lng_local_storage_empty",
        /// Action button: Clear Cache.
        ClearCache => "luxury_ClearDocumentCache",
        /// Downloads manager section title.
        DownloadsSection => "lng_downloads_section",
        /// Download item context action: View in chat.
        DownloadsViewInChat => "lng_downloads_view_in_chat",
        /// Setting: remove `utm_*`, `fbclid`, and similar tracking query parameters.
        StripLinkTracking => "luxury_StripLinkTracking",
        /// Setting: skip external URL confirmation prompt.
        DisableOpenLinkWarning => "luxury_DisableOpenLinkWarning",
        /// Setting: hide sponsored channel/search messages.
        DisableAds => "luxury_DisableAds",
        /// Setting: hide Stories strip and story mentions.
        DisableStories => "luxury_DisableStories",
        /// Setting: ignore per-chat custom wallpapers from remote peers.
        DisableCustomBackgrounds => "luxury_DisableCustomBackgrounds",
        /// Setting: hide notification badge count on taskbar/tray icon.
        HideNotificationBadge => "luxury_HideNotificationBadge",
        /// Setting: hide unread counters in chat list and folders.
        HideNotificationCounters => "luxury_HideNotificationCounters",
        /// Setting: hide emoji statuses and Premium stars on peers.
        HidePremiumStatuses => "luxury_HidePremiumStatuses",
        /// Setting: enable client-side local Telegram Premium appearance.
        LocalPremium => "luxury_LocalPremium",
        /// Disclaimer displayed when enabling Local Telegram Premium.
        LocalPremiumNotice => "luxury_LocalPremiumNotice",
        /// Streamer Mode master toggle.
        StreamerModeToggle => "luxury_StreamerModeToggle",
        /// Tray action: enable Streamer Mode.
        StreamerModeEnable => "luxury_EnableStreamerModeTray",
        /// Tray action: disable Streamer Mode.
        StreamerModeDisable => "luxury_DisableStreamerModeTray",
        /// Appearance settings section: App Icon picker.
        AppIconHeader => "luxury_AppIconHeader",
        /// Setting: prompt to send crash diagnostics after unexpected exit.
        CrashReporting => "luxury_CrashReporting",
        /// Action: update `LuxuryGram` to latest verified release.
        UpdateLuxuryGram => "luxury_UpdateLuxuryGram",
        /// Button: check for updates manually.
        UpdateCheckNow => "lng_settings_check_now",
        /// Updater status while querying release feed.
        UpdateChecking => "lng_settings_update_checking",
        /// Updater status when already on latest release.
        UpdateLatestInstalled => "lng_settings_latest_installed",
        /// Updater status when new signed update is ready.
        UpdateReady => "lng_settings_update_ready",
        /// Updater status when update check fails.
        UpdateFailed => "lng_settings_update_fail",
        /// External link label: GitHub Releases.
        LinksGitHubReleases => "luxury_GitHubReleases",
        /// External link label: Repository.
        LinksRepository => "luxury_LinksRepository",
        /// External link label: Issue Tracker.
        LinksIssues => "luxury_LinksIssues",
        /// External link label: Documentation.
        LinksDocumentation => "luxury_LinksDocumentation",
    },
}
