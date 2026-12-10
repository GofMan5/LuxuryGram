// This is the source code of AyuGram for Desktop.
//
// We do not and cannot prevent the use of our code,
// but be respectful and credit the original author.
//
// Copyright @Radolyn, 2026
#pragma once

// Only the name nlohmann::json is needed here, and this header reaches ~130
// translation units. The 25k-line json.hpp belongs in the .cpp files that
// actually build or parse a json value.
#include "luxury/libs/json_fwd.hpp"
#include "luxury/luxury_ui_settings.h"
#include "base/weak_ptr.h"
#include "rpl/lifetime.h"
#include "rpl/producer.h"
#include "rpl/variable.h"
#include <array>
#include <map>
#include <unordered_set>

namespace Main {
class Session;
}

enum class PeerIdDisplay {
	Hidden = 0,
	TelegramApi = 1,
	BotApi = 2,
};

enum class ChannelBottomButton {
	Hidden = 0,
	MuteUnmute = 1,
	DiscussWithFallback = 2,
};

enum class ContextMenuVisibility {
	Hidden = 0,
	Visible = 1,
	VisibleWithModifier = 2,
};

enum class TranslationProvider {
	Telegram = 0,
	Google = 1,
	Yandex = 2,
	Native = 3,
};

enum class WebSocketTransport {
	Off = 0,
	Auto = 1,
	Always = 2,
};

enum class SendWithoutSoundOption {
	Never = 0,
	InGhostMode = 1,
	Always = 2,
};

// The json mappings for the enums above live in luxury_settings.cpp, next to
// the only code that serializes them.

class GhostModeAccountSettings : public base::has_weak_ptr {
public:
	GhostModeAccountSettings();

	[[nodiscard]] bool sendReadMessages() const { return _sendReadMessages.current(); }
	[[nodiscard]] bool sendReadStories() const { return _sendReadStories.current(); }
	[[nodiscard]] bool sendOnlinePackets() const { return _sendOnlinePackets.current(); }
	[[nodiscard]] bool sendUploadProgress() const { return _sendUploadProgress.current(); }
	[[nodiscard]] bool sendOfflinePacketAfterOnline() const { return _sendOfflinePacketAfterOnline.current(); }
	[[nodiscard]] bool markReadAfterAction() const { return _markReadAfterAction.current(); }
	[[nodiscard]] bool useScheduledMessages() const { return _useScheduledMessages.current(); }
	[[nodiscard]] SendWithoutSoundOption sendWithoutSound() const { return _sendWithoutSound.current(); }
	[[nodiscard]] bool shouldSendWithoutSound() const;
	[[nodiscard]] bool suggestGhostModeBeforeViewingStory() const { return _suggestGhostModeBeforeViewingStory.current(); }
	[[nodiscard]] bool isGhostModeActive() const { return _ghostModeActive.current(); }
	[[nodiscard]] bool isUseScheduledMessages() const { return isGhostModeActive() && useScheduledMessages(); }

	[[nodiscard]] bool sendReadMessagesLocked() const { return _sendReadMessagesLocked.current(); }
	[[nodiscard]] bool sendReadStoriesLocked() const { return _sendReadStoriesLocked.current(); }
	[[nodiscard]] bool sendOnlinePacketsLocked() const { return _sendOnlinePacketsLocked.current(); }
	[[nodiscard]] bool sendUploadProgressLocked() const { return _sendUploadProgressLocked.current(); }
	[[nodiscard]] bool sendOfflinePacketAfterOnlineLocked() const { return _sendOfflinePacketAfterOnlineLocked.current(); }

	void setSendReadMessages(bool val);
	void setSendReadStories(bool val);
	void setSendOnlinePackets(bool val);
	void setSendUploadProgress(bool val);
	void setSendOfflinePacketAfterOnline(bool val);
	void setMarkReadAfterAction(bool val);
	void setUseScheduledMessages(bool val);
	void setSendWithoutSound(SendWithoutSoundOption val);
	void setSuggestGhostModeBeforeViewingStory(bool val);
	void setGhostModeEnabled(bool val);
	[[nodiscard]] const std::array<uint64, 5> &privacyRevisions() const { return _privacyRevisions; }

	void setSendReadMessagesLocked(bool val);
	void setSendReadStoriesLocked(bool val);
	void setSendOnlinePacketsLocked(bool val);
	void setSendUploadProgressLocked(bool val);
	void setSendOfflinePacketAfterOnlineLocked(bool val);

	[[nodiscard]] rpl::producer<bool> sendReadMessagesValue() const { return _sendReadMessages.value(); }
	[[nodiscard]] rpl::producer<bool> sendReadMessagesChanges() const { return _sendReadMessages.changes(); }
	[[nodiscard]] rpl::producer<bool> sendReadStoriesValue() const { return _sendReadStories.value(); }
	[[nodiscard]] rpl::producer<bool> sendReadStoriesChanges() const { return _sendReadStories.changes(); }
	[[nodiscard]] rpl::producer<bool> sendOnlinePacketsValue() const { return _sendOnlinePackets.value(); }
	[[nodiscard]] rpl::producer<bool> sendOnlinePacketsChanges() const { return _sendOnlinePackets.changes(); }
	[[nodiscard]] rpl::producer<bool> sendUploadProgressValue() const { return _sendUploadProgress.value(); }
	[[nodiscard]] rpl::producer<bool> sendUploadProgressChanges() const { return _sendUploadProgress.changes(); }
	[[nodiscard]] rpl::producer<bool> sendOfflinePacketAfterOnlineValue() const { return _sendOfflinePacketAfterOnline.value(); }
	[[nodiscard]] rpl::producer<bool> sendOfflinePacketAfterOnlineChanges() const { return _sendOfflinePacketAfterOnline.changes(); }
	[[nodiscard]] rpl::producer<bool> markReadAfterActionValue() const { return _markReadAfterAction.value(); }
	[[nodiscard]] rpl::producer<bool> markReadAfterActionChanges() const { return _markReadAfterAction.changes(); }
	[[nodiscard]] rpl::producer<bool> useScheduledMessagesValue() const { return _useScheduledMessages.value(); }
	[[nodiscard]] rpl::producer<bool> useScheduledMessagesChanges() const { return _useScheduledMessages.changes(); }
	[[nodiscard]] rpl::producer<SendWithoutSoundOption> sendWithoutSoundValue() const { return _sendWithoutSound.value(); }
	[[nodiscard]] rpl::producer<SendWithoutSoundOption> sendWithoutSoundChanges() const { return _sendWithoutSound.changes(); }
	[[nodiscard]] rpl::producer<bool> suggestGhostModeBeforeViewingStoryValue() const { return _suggestGhostModeBeforeViewingStory.value(); }
	[[nodiscard]] rpl::producer<bool> suggestGhostModeBeforeViewingStoryChanges() const { return _suggestGhostModeBeforeViewingStory.changes(); }
	// Lock changes also notify when the aggregate value stays the same.
	[[nodiscard]] rpl::producer<bool> ghostModeActiveValue() const { return _ghostModeActive.value(); }
	[[nodiscard]] rpl::producer<bool> ghostModeActiveChanges() const { return _ghostModeActive.changes(); }

	[[nodiscard]] rpl::producer<bool> sendReadMessagesLockedValue() const { return _sendReadMessagesLocked.value(); }
	[[nodiscard]] rpl::producer<bool> sendReadMessagesLockedChanges() const { return _sendReadMessagesLocked.changes(); }
	[[nodiscard]] rpl::producer<bool> sendReadStoriesLockedValue() const { return _sendReadStoriesLocked.value(); }
	[[nodiscard]] rpl::producer<bool> sendReadStoriesLockedChanges() const { return _sendReadStoriesLocked.changes(); }
	[[nodiscard]] rpl::producer<bool> sendOnlinePacketsLockedValue() const { return _sendOnlinePacketsLocked.value(); }
	[[nodiscard]] rpl::producer<bool> sendOnlinePacketsLockedChanges() const { return _sendOnlinePacketsLocked.changes(); }
	[[nodiscard]] rpl::producer<bool> sendUploadProgressLockedValue() const { return _sendUploadProgressLocked.value(); }
	[[nodiscard]] rpl::producer<bool> sendUploadProgressLockedChanges() const { return _sendUploadProgressLocked.changes(); }
	[[nodiscard]] rpl::producer<bool> sendOfflinePacketAfterOnlineLockedValue() const { return _sendOfflinePacketAfterOnlineLocked.value(); }
	[[nodiscard]] rpl::producer<bool> sendOfflinePacketAfterOnlineLockedChanges() const { return _sendOfflinePacketAfterOnlineLocked.changes(); }

	friend void to_json(nlohmann::json &j, const GhostModeAccountSettings &s);
	friend void from_json(const nlohmann::json &j, GhostModeAccountSettings &s);

private:
	friend class LuxurySettings;

	bool _startupGhostApplied = false;
	std::array<uint64, 5> _privacyRevisions = {};
	rpl::variable<bool> _sendReadMessages = true;
	rpl::variable<bool> _sendReadStories = true;
	rpl::variable<bool> _sendOnlinePackets = true;
	rpl::variable<bool> _sendUploadProgress = true;
	rpl::variable<bool> _sendOfflinePacketAfterOnline = false;
	rpl::variable<bool> _markReadAfterAction = true;
	rpl::variable<bool> _useScheduledMessages = false;
	rpl::variable<SendWithoutSoundOption> _sendWithoutSound = SendWithoutSoundOption::Never;
	rpl::variable<bool> _suggestGhostModeBeforeViewingStory = true;
	rpl::variable<bool> _ghostModeActive = false;

	rpl::variable<bool> _sendReadMessagesLocked = false;
	rpl::variable<bool> _sendReadStoriesLocked = false;
	rpl::variable<bool> _sendOnlinePacketsLocked = false;
	rpl::variable<bool> _sendUploadProgressLocked = false;
	rpl::variable<bool> _sendOfflinePacketAfterOnlineLocked = false;
	rpl::lifetime _lifetime;
};

void to_json(nlohmann::json &j, const GhostModeAccountSettings &s);
void from_json(const nlohmann::json &j, GhostModeAccountSettings &s);

class MessageShotSettings {
public:
	[[nodiscard]] bool showBackground() const { return _showBackground.current(); }
	[[nodiscard]] bool showDate() const { return _showDate.current(); }
	[[nodiscard]] bool showReactions() const { return _showReactions.current(); }
	[[nodiscard]] bool showHeaderDecorations() const { return _showHeaderDecorations.current(); }
	[[nodiscard]] bool showColorfulReplies() const { return _showColorfulReplies.current(); }
	[[nodiscard]] bool revealSpoilers() const { return _revealSpoilers.current(); }
	[[nodiscard]] bool anonymous() const { return _anonymous.current(); }
	[[nodiscard]] int embeddedThemeType() const { return _embeddedThemeType.current(); }
	[[nodiscard]] uint32 embeddedThemeAccentColor() const { return _embeddedThemeAccentColor.current(); }
	[[nodiscard]] uint64 cloudThemeId() const { return _cloudThemeId.current(); }
	[[nodiscard]] uint64 cloudThemeAccessHash() const { return _cloudThemeAccessHash.current(); }
	[[nodiscard]] uint64 cloudThemeDocumentId() const { return _cloudThemeDocumentId.current(); }
	[[nodiscard]] const QString &cloudThemeTitle() const { return _cloudThemeTitle.current(); }
	[[nodiscard]] uint64 cloudThemeAccountId() const { return _cloudThemeAccountId.current(); }

	void setShowBackground(bool val);
	void setShowDate(bool val);
	void setShowReactions(bool val);
	void setShowHeaderDecorations(bool val);
	void setShowColorfulReplies(bool val);
	void setRevealSpoilers(bool val);
	void setAnonymous(bool val);

	void setEmbeddedTheme(int type, uint32 accentColor = 0);
	void setCloudTheme(uint64 accountId, uint64 id, uint64 accessHash, uint64 documentId, const QString &title);
	void clearTheme();

	friend void to_json(nlohmann::json &j, const MessageShotSettings &s);
	friend void from_json(const nlohmann::json &j, MessageShotSettings &s);

private:
	friend class LuxurySettings;
	[[nodiscard]] bool isCloudThemeEmpty() const;
	void clearCloudThemeData();

	rpl::variable<bool> _showBackground = true;
	rpl::variable<bool> _showDate = false;
	rpl::variable<bool> _showReactions = false;
	rpl::variable<bool> _showHeaderDecorations = true;
	rpl::variable<bool> _showColorfulReplies = true;
	rpl::variable<bool> _revealSpoilers = true;
	// Off by default: a shot that silently renamed everyone would be worse than
	// no shot at all.
	rpl::variable<bool> _anonymous = false;

	rpl::variable<int> _embeddedThemeType = -1;
	rpl::variable<uint32> _embeddedThemeAccentColor = 0;

	rpl::variable<uint64> _cloudThemeId = 0;
	rpl::variable<uint64> _cloudThemeAccessHash = 0;
	rpl::variable<uint64> _cloudThemeDocumentId = 0;
	rpl::variable<QString> _cloudThemeTitle;
	rpl::variable<uint64> _cloudThemeAccountId = 0;

};

void to_json(nlohmann::json &j, const MessageShotSettings &s);
void from_json(const nlohmann::json &j, MessageShotSettings &s);

class LuxurySettings {
public:
	LuxurySettings(const LuxurySettings &) = delete;
	LuxurySettings &operator=(const LuxurySettings &) = delete;
	LuxurySettings(LuxurySettings &&) noexcept = default;
	LuxurySettings &operator=(LuxurySettings &&) noexcept = default;

	[[nodiscard]] static LuxurySettings &getInstance();

	static void load();

	// Schedules a write. Every setter calls this, and the avatar corners
	// slider calls it on every mouse move.
	static void save();

	// Writes a scheduled save out right now. Call before the app dies.
	static void saveIfScheduled();

	// Back to the defaults, applying every side effect the setters carry. Returns
	// true when a setting only a restart can apply actually changed.
	[[nodiscard]] static bool reset();

	[[nodiscard]] static GhostModeAccountSettings &ghost(not_null<Main::Session*> session);
	[[nodiscard]] static GhostModeAccountSettings &ghost(uint64 userId);
	[[nodiscard]] static GhostModeAccountSettings &ghostProfile(uint64 profileId);
	static void applyStartupGhost(GhostModeAccountSettings &profile);
	[[nodiscard]] static GhostModeAccountSettings &ghost();

	[[nodiscard]] bool useGlobalGhostMode() const { return _useGlobalGhostMode.current(); }
	void setUseGlobalGhostMode(bool val);

	[[nodiscard]] MessageShotSettings &messageShotSettings() { return _messageShotSettings; }
	[[nodiscard]] const MessageShotSettings &messageShotSettings() const { return _messageShotSettings; }

	void addShadowBan(int64 id);
	void removeShadowBan(int64 id);
	[[nodiscard]] bool isShadowBanned(const int64 id) const { return _shadowBanIds.contains(id); }
	[[nodiscard]] const std::unordered_set<int64> &shadowBanIds() const { return _shadowBanIds; }

	// Watched chats: the ones whose media is fetched as it arrives, so that a
	// message deleted later still has its file. Keyed by getDialogIdFromPeer, the
	// same key the deleted-message rows use. Peer ids are global in Telegram, so
	// one set covers every account.
	void setWatched(int64 dialogId, bool watched);
	[[nodiscard]] bool isWatched(const int64 dialogId) const { return _watchedDialogs.contains(dialogId); }
	[[nodiscard]] const std::unordered_set<int64> &watchedDialogs() const { return _watchedDialogs; }
	// Checked before anything else on every incoming message, so it has to be
	// the cheapest question the watcher can ask.
	[[nodiscard]] bool watchAnything() const { return !_watchedDialogs.empty(); }

	void validate();

	[[nodiscard]] bool saveDeletedMessages() const { return _saveDeletedMessages.current(); }
	[[nodiscard]] bool saveDeletedMessagesEvenWhenLocked() const { return _saveDeletedMessagesEvenWhenLocked.current(); }
	[[nodiscard]] bool trackOnlineHistory() const { return _trackOnlineHistory.current(); }
	[[nodiscard]] bool trackOnlineEvenWhenLocked() const { return _trackOnlineEvenWhenLocked.current(); }
	[[nodiscard]] bool disableChatSelectionLimit() const { return _disableChatSelectionLimit.current(); }
	[[nodiscard]] bool saveMessagesHistory() const { return _saveMessagesHistory.current(); }
	[[nodiscard]] bool saveForBots() const { return _saveForBots.current(); }
	[[nodiscard]] bool filtersEnabled() const { return _filtersEnabled.current(); }
	[[nodiscard]] bool filtersEnabledInChats() const { return _filtersEnabledInChats.current(); }
	[[nodiscard]] bool hideFromBlocked() const { return _hideFromBlocked.current(); }
	[[nodiscard]] bool semiTransparentDeletedMessages() const { return _semiTransparentDeletedMessages.current(); }
	[[nodiscard]] bool disableAds() const { return _disableAds.current(); }
	[[nodiscard]] bool disableStories() const { return _disableStories.current(); }
	[[nodiscard]] bool disableCustomBackgrounds() const { return _disableCustomBackgrounds.current(); }
	[[nodiscard]] bool hidePremiumStatuses() const { return _hidePremiumStatuses.current(); }
	[[nodiscard]] bool showOnlyAddedEmojisAndStickers() const { return _showOnlyAddedEmojisAndStickers.current(); }
	[[nodiscard]] bool collapseSimilarChannels() const { return _collapseSimilarChannels.current(); }
	[[nodiscard]] bool hideSimilarChannels() const { return _hideSimilarChannels.current(); }
	[[nodiscard]] int messageBubbleRadius() const { return _messageBubbleRadius.current(); }
	[[nodiscard]] bool disableOpenLinkWarning() const { return _disableOpenLinkWarning.current(); }
	[[nodiscard]] double wideMultiplier() const { return _wideMultiplier.current(); }
	[[nodiscard]] bool spoofWebviewAsAndroid() const { return _spoofWebviewAsAndroid.current(); }
	[[nodiscard]] bool increaseWebviewHeight() const { return _increaseWebviewHeight.current(); }
	[[nodiscard]] bool increaseWebviewWidth() const { return _increaseWebviewWidth.current(); }
	[[nodiscard]] bool materialSwitches() const { return _materialSwitches.current(); }
	[[nodiscard]] bool removeMessageTail() const { return _removeMessageTail.current(); }
	[[nodiscard]] bool disableNotificationsDelay() const { return _disableNotificationsDelay.current(); }
	[[nodiscard]] bool localPremium() const { return _localPremium.current(); }
	[[nodiscard]] bool showChannelReactions() const { return _showChannelReactions.current(); }
	[[nodiscard]] bool showGroupReactions() const { return _showGroupReactions.current(); }
	[[nodiscard]] bool showPrivateChatReactions() const { return _showPrivateChatReactions.current(); }
	[[nodiscard]] const QString &appIcon() const { return _appIcon.current(); }
	[[nodiscard]] bool simpleQuotesAndReplies() const { return _simpleQuotesAndReplies.current(); }
	[[nodiscard]] bool hideFastShare() const { return _hideFastShare.current(); }
	[[nodiscard]] bool replaceBottomInfoWithIcons() const { return _replaceBottomInfoWithIcons.current(); }
	[[nodiscard]] const QString &deletedMark() const { return _deletedMark.current(); }
	[[nodiscard]] QString editedMark() const;
	[[nodiscard]] bool unlimitedRecentStickers() const { return _unlimitedRecentStickers.current(); }
	[[nodiscard]] bool unlimitedFavedStickers() const { return _unlimitedFavedStickers.current(); }
	[[nodiscard]] ContextMenuVisibility showReactionsPanelInContextMenu() const { return _showReactionsPanelInContextMenu.current(); }
	[[nodiscard]] ContextMenuVisibility showViewsPanelInContextMenu() const { return _showViewsPanelInContextMenu.current(); }
	[[nodiscard]] ContextMenuVisibility showHideMessageInContextMenu() const { return _showHideMessageInContextMenu.current(); }
	[[nodiscard]] ContextMenuVisibility showUserMessagesInContextMenu() const { return _showUserMessagesInContextMenu.current(); }
	[[nodiscard]] ContextMenuVisibility showMessageDetailsInContextMenu() const { return _showMessageDetailsInContextMenu.current(); }
	[[nodiscard]] ContextMenuVisibility showRepeatMessageInContextMenu() const { return _showRepeatMessageInContextMenu.current(); }
	[[nodiscard]] ContextMenuVisibility showAddFilterInContextMenu() const { return _showAddFilterInContextMenu.current(); }
	[[nodiscard]] ContextMenuVisibility showTranslateInContextMenu() const { return _showTranslateInContextMenu.current(); }
	[[nodiscard]] ContextMenuVisibility showEditsHistoryInContextMenu() const { return _showEditsHistoryInContextMenu.current(); }
	[[nodiscard]] ContextMenuVisibility showReadUntilInContextMenu() const { return _showReadUntilInContextMenu.current(); }
	[[nodiscard]] ContextMenuVisibility showExpireMediaInContextMenu() const { return _showExpireMediaInContextMenu.current(); }
	[[nodiscard]] ContextMenuVisibility showForwardVariantsInContextMenu() const { return _showForwardVariantsInContextMenu.current(); }
	[[nodiscard]] bool showAttachButtonInMessageField() const { return _showAttachButtonInMessageField.current(); }
	[[nodiscard]] bool showCommandsButtonInMessageField() const { return _showCommandsButtonInMessageField.current(); }
	[[nodiscard]] bool showEmojiButtonInMessageField() const { return _showEmojiButtonInMessageField.current(); }
	[[nodiscard]] bool showMicrophoneButtonInMessageField() const { return _showMicrophoneButtonInMessageField.current(); }
	[[nodiscard]] bool showAutoDeleteButtonInMessageField() const { return _showAutoDeleteButtonInMessageField.current(); }
	[[nodiscard]] bool showGiftButtonInMessageField() const { return _showGiftButtonInMessageField.current(); }
	[[nodiscard]] bool showAiEditorButtonInMessageField() const { return _showAiEditorButtonInMessageField.current(); }
	[[nodiscard]] bool showAttachPopup() const { return _showAttachPopup.current(); }
	[[nodiscard]] bool showEmojiPopup() const { return _showEmojiPopup.current(); }
	[[nodiscard]] bool showMyProfileInDrawer() const { return _showMyProfileInDrawer.current(); }
	[[nodiscard]] bool showBotsInDrawer() const { return _showBotsInDrawer.current(); }
	[[nodiscard]] bool showNewGroupInDrawer() const { return _showNewGroupInDrawer.current(); }
	[[nodiscard]] bool showNewChannelInDrawer() const { return _showNewChannelInDrawer.current(); }
	[[nodiscard]] bool showContactsInDrawer() const { return _showContactsInDrawer.current(); }
	[[nodiscard]] bool showCallsInDrawer() const { return _showCallsInDrawer.current(); }
	[[nodiscard]] bool showSavedMessagesInDrawer() const { return _showSavedMessagesInDrawer.current(); }
	[[nodiscard]] bool showLReadToggleInDrawer() const { return _showLReadToggleInDrawer.current(); }
	[[nodiscard]] bool showSReadToggleInDrawer() const { return _showSReadToggleInDrawer.current(); }
	[[nodiscard]] bool showNightModeToggleInDrawer() const { return _showNightModeToggleInDrawer.current(); }
	[[nodiscard]] bool showGhostToggleInDrawer() const { return _showGhostToggleInDrawer.current(); }
	[[nodiscard]] bool showStreamerToggleInDrawer() const { return _showStreamerToggleInDrawer.current(); }
	[[nodiscard]] bool showGhostToggleInTray() const { return _showGhostToggleInTray.current(); }
	[[nodiscard]] bool showStreamerToggleInTray() const { return _showStreamerToggleInTray.current(); }
	[[nodiscard]] const QString &monoFont() const { return _monoFont.current(); }
	[[nodiscard]] bool hideNotificationCounters() const { return _hideNotificationCounters.current(); }
	[[nodiscard]] bool hideNotificationBadge() const { return _hideNotificationBadge.current(); }
	[[nodiscard]] bool hideAllChatsFolder() const { return _hideAllChatsFolder.current(); }
	[[nodiscard]] ChannelBottomButton channelBottomButton() const { return _channelBottomButton.current(); }
	[[nodiscard]] bool quickAdminShortcuts() const { return _quickAdminShortcuts.current(); }
	[[nodiscard]] bool disableGreetingSticker() const { return _disableGreetingSticker.current(); }
	[[nodiscard]] PeerIdDisplay showPeerId() const { return _showPeerId.current(); }
	[[nodiscard]] bool showMessageSeconds() const { return _showMessageSeconds.current(); }
	[[nodiscard]] bool showLastSeenSeconds() const { return _showLastSeenSeconds.current(); }
	[[nodiscard]] bool showMessageShot() const { return _showMessageShot.current(); }
	[[nodiscard]] bool compactSelectionToolbar() const { return _compactSelectionToolbar.current(); }
	[[nodiscard]] bool filterZalgo() const { return _filterZalgo.current(); }
	[[nodiscard]] bool stickerConfirmation() const { return _stickerConfirmation.current(); }
	[[nodiscard]] bool gifConfirmation() const { return _gifConfirmation.current(); }
	[[nodiscard]] bool voiceConfirmation() const { return _voiceConfirmation.current(); }
	[[nodiscard]] bool roundConfirmation() const { return _roundConfirmation.current(); }
	[[nodiscard]] TranslationProvider translationProvider() const { return _translationProvider.current(); }
	[[nodiscard]] WebSocketTransport webSocketTransport() const { return _webSocketTransport.current(); }
	[[nodiscard]] bool webAppProxyBypass() const { return _webAppProxyBypass.current(); }
	[[nodiscard]] bool funStatEnabled() const { return _funStatEnabled.current(); }
	[[nodiscard]] const QString &funStatApiKey() const { return _funStatApiKey.current(); }
	[[nodiscard]] const QString &funStatBaseUrl() const { return _funStatBaseUrl.current(); }
	[[nodiscard]] bool isFunStatActive() const {
		return _funStatEnabled.current() && !_funStatApiKey.current().trimmed().isEmpty();
	}
	[[nodiscard]] bool adaptiveCoverColor() const { return _adaptiveCoverColor.current(); }
	[[nodiscard]] bool improveLinkPreviews() const { return _improveLinkPreviews.current(); }
	[[nodiscard]] bool crashReporting() const { return _crashReporting.current(); }
	[[nodiscard]] int avatarCorners() const { return _avatarCorners.current(); }
	[[nodiscard]] int menuRadius() const { return _menuRadius.current(); }
	[[nodiscard]] bool singleCornerRadius() const { return _singleCornerRadius.current(); }
	[[nodiscard]] bool streamerMode() const { return _streamerMode.current(); }

	void setSaveDeletedMessages(bool val);
	void setSaveDeletedMessagesEvenWhenLocked(bool val);
	void setTrackOnlineHistory(bool val);
	void setTrackOnlineEvenWhenLocked(bool val);
	void setDisableChatSelectionLimit(bool val);
	void setSaveMessagesHistory(bool val);
	void setSaveForBots(bool val);
	void setFiltersEnabled(bool val);
	void setFiltersEnabledInChats(bool val);
	void setHideFromBlocked(bool val);
	void setSemiTransparentDeletedMessages(bool val);
	void setDisableAds(bool val);
	void setDisableStories(bool val);
	void setDisableCustomBackgrounds(bool val);
	void setHidePremiumStatuses(bool val);
	void setShowOnlyAddedEmojisAndStickers(bool val);
	void setCollapseSimilarChannels(bool val);
	void setHideSimilarChannels(bool val);
	void setMessageBubbleRadius(int val);
	void setDisableOpenLinkWarning(bool val);
	void setWideMultiplier(double val);
	void setSpoofWebviewAsAndroid(bool val);
	void setIncreaseWebviewHeight(bool val);
	void setIncreaseWebviewWidth(bool val);
	void setMaterialSwitches(bool val);
	void setRemoveMessageTail(bool val);
	void setDisableNotificationsDelay(bool val);
	void setLocalPremium(bool val);
	void setShowChannelReactions(bool val);
	void setShowGroupReactions(bool val);
	void setShowPrivateChatReactions(bool val);
	void setAppIcon(const QString &val);
	void setSimpleQuotesAndReplies(bool val);
	void setHideFastShare(bool val);
	void setReplaceBottomInfoWithIcons(bool val);
	void setDeletedMark(const QString &val);
	void setEditedMark(const QString &val);
	void setUnlimitedRecentStickers(bool val);
	void setUnlimitedFavedStickers(bool val);
	void setShowReactionsPanelInContextMenu(ContextMenuVisibility val);
	void setShowViewsPanelInContextMenu(ContextMenuVisibility val);
	void setShowHideMessageInContextMenu(ContextMenuVisibility val);
	void setShowUserMessagesInContextMenu(ContextMenuVisibility val);
	void setShowMessageDetailsInContextMenu(ContextMenuVisibility val);
	void setShowRepeatMessageInContextMenu(ContextMenuVisibility val);
	void setShowAddFilterInContextMenu(ContextMenuVisibility val);
	void setShowTranslateInContextMenu(ContextMenuVisibility val);
	void setShowEditsHistoryInContextMenu(ContextMenuVisibility val);
	void setShowReadUntilInContextMenu(ContextMenuVisibility val);
	void setShowExpireMediaInContextMenu(ContextMenuVisibility val);
	void setShowForwardVariantsInContextMenu(ContextMenuVisibility val);
	void setShowAttachButtonInMessageField(bool val);
	void setShowCommandsButtonInMessageField(bool val);
	void setShowEmojiButtonInMessageField(bool val);
	void setShowMicrophoneButtonInMessageField(bool val);
	void setShowAutoDeleteButtonInMessageField(bool val);
	void setShowGiftButtonInMessageField(bool val);
	void setShowAiEditorButtonInMessageField(bool val);
	void setShowAttachPopup(bool val);
	void setShowEmojiPopup(bool val);
	void setShowMyProfileInDrawer(bool val);
	void setShowBotsInDrawer(bool val);
	void setShowNewGroupInDrawer(bool val);
	void setShowNewChannelInDrawer(bool val);
	void setShowContactsInDrawer(bool val);
	void setShowCallsInDrawer(bool val);
	void setShowSavedMessagesInDrawer(bool val);
	void setShowLReadToggleInDrawer(bool val);
	void setShowSReadToggleInDrawer(bool val);
	void setShowNightModeToggleInDrawer(bool val);
	void setShowGhostToggleInDrawer(bool val);
	void setShowStreamerToggleInDrawer(bool val);
	void setShowGhostToggleInTray(bool val);
	void setShowStreamerToggleInTray(bool val);
	void setMonoFont(const QString &val);
	void setHideNotificationCounters(bool val);
	void setHideNotificationBadge(bool val);
	void setHideAllChatsFolder(bool val);
	void setChannelBottomButton(ChannelBottomButton val);
	void setQuickAdminShortcuts(bool val);
	void setDisableGreetingSticker(bool val);
	void setShowPeerId(PeerIdDisplay val);
	void setShowMessageSeconds(bool val);
	void setShowLastSeenSeconds(bool val);
	void setShowMessageShot(bool val);
	void setCompactSelectionToolbar(bool val);
	void setFilterZalgo(bool val);
	void setStickerConfirmation(bool val);
	void setGifConfirmation(bool val);
	void setVoiceConfirmation(bool val);
	void setRoundConfirmation(bool val);
	void setTranslationProvider(TranslationProvider val);
	void setWebSocketTransport(WebSocketTransport val);
	void setWebAppProxyBypass(bool val);
	void setFunStatEnabled(bool val);
	void setFunStatApiKey(const QString &val);
	void setFunStatBaseUrl(const QString &val);
	void setAdaptiveCoverColor(bool val);
	void setImproveLinkPreviews(bool val);
	void setCrashReporting(bool val);
	void setAvatarCorners(int val);
	void setMenuRadius(int val);
	void setSingleCornerRadius(bool val);
	void setStreamerMode(bool val);

	[[nodiscard]] rpl::producer<bool> useGlobalGhostModeValue() const { return _useGlobalGhostMode.value(); }
	[[nodiscard]] rpl::producer<bool> useGlobalGhostModeChanges() const { return _useGlobalGhostMode.changes(); }
	[[nodiscard]] rpl::producer<bool> saveDeletedMessagesValue() const { return _saveDeletedMessages.value(); }
	[[nodiscard]] rpl::producer<bool> saveDeletedMessagesChanges() const { return _saveDeletedMessages.changes(); }
	[[nodiscard]] rpl::producer<bool> saveDeletedMessagesEvenWhenLockedValue() const { return _saveDeletedMessagesEvenWhenLocked.value(); }
	[[nodiscard]] rpl::producer<bool> saveDeletedMessagesEvenWhenLockedChanges() const { return _saveDeletedMessagesEvenWhenLocked.changes(); }
	[[nodiscard]] rpl::producer<bool> trackOnlineHistoryValue() const { return _trackOnlineHistory.value(); }
	[[nodiscard]] rpl::producer<bool> trackOnlineHistoryChanges() const { return _trackOnlineHistory.changes(); }
	[[nodiscard]] rpl::producer<bool> trackOnlineEvenWhenLockedValue() const { return _trackOnlineEvenWhenLocked.value(); }
	[[nodiscard]] rpl::producer<bool> trackOnlineEvenWhenLockedChanges() const { return _trackOnlineEvenWhenLocked.changes(); }
	[[nodiscard]] rpl::producer<bool> disableChatSelectionLimitValue() const { return _disableChatSelectionLimit.value(); }
	[[nodiscard]] rpl::producer<bool> disableChatSelectionLimitChanges() const { return _disableChatSelectionLimit.changes(); }
	[[nodiscard]] rpl::producer<bool> saveMessagesHistoryValue() const { return _saveMessagesHistory.value(); }
	[[nodiscard]] rpl::producer<bool> saveMessagesHistoryChanges() const { return _saveMessagesHistory.changes(); }
	[[nodiscard]] rpl::producer<bool> saveForBotsValue() const { return _saveForBots.value(); }
	[[nodiscard]] rpl::producer<bool> saveForBotsChanges() const { return _saveForBots.changes(); }
	[[nodiscard]] rpl::producer<bool> filtersEnabledValue() const { return _filtersEnabled.value(); }
	[[nodiscard]] rpl::producer<bool> filtersEnabledChanges() const { return _filtersEnabled.changes(); }
	[[nodiscard]] rpl::producer<bool> filtersEnabledInChatsValue() const { return _filtersEnabledInChats.value(); }
	[[nodiscard]] rpl::producer<bool> filtersEnabledInChatsChanges() const { return _filtersEnabledInChats.changes(); }
	[[nodiscard]] rpl::producer<bool> hideFromBlockedValue() const { return _hideFromBlocked.value(); }
	[[nodiscard]] rpl::producer<bool> hideFromBlockedChanges() const { return _hideFromBlocked.changes(); }
	[[nodiscard]] rpl::producer<bool> semiTransparentDeletedMessagesValue() const { return _semiTransparentDeletedMessages.value(); }
	[[nodiscard]] rpl::producer<bool> semiTransparentDeletedMessagesChanges() const { return _semiTransparentDeletedMessages.changes(); }
	[[nodiscard]] rpl::producer<bool> disableAdsValue() const { return _disableAds.value(); }
	[[nodiscard]] rpl::producer<bool> disableAdsChanges() const { return _disableAds.changes(); }
	[[nodiscard]] rpl::producer<bool> disableStoriesValue() const { return _disableStories.value(); }
	[[nodiscard]] rpl::producer<bool> disableStoriesChanges() const { return _disableStories.changes(); }
	[[nodiscard]] rpl::producer<bool> disableCustomBackgroundsValue() const { return _disableCustomBackgrounds.value(); }
	[[nodiscard]] rpl::producer<bool> disableCustomBackgroundsChanges() const { return _disableCustomBackgrounds.changes(); }
	[[nodiscard]] rpl::producer<bool> hidePremiumStatusesValue() const { return _hidePremiumStatuses.value(); }
	[[nodiscard]] rpl::producer<bool> hidePremiumStatusesChanges() const { return _hidePremiumStatuses.changes(); }
	[[nodiscard]] rpl::producer<bool> showOnlyAddedEmojisAndStickersValue() const { return _showOnlyAddedEmojisAndStickers.value(); }
	[[nodiscard]] rpl::producer<bool> showOnlyAddedEmojisAndStickersChanges() const { return _showOnlyAddedEmojisAndStickers.changes(); }
	[[nodiscard]] rpl::producer<bool> collapseSimilarChannelsValue() const { return _collapseSimilarChannels.value(); }
	[[nodiscard]] rpl::producer<bool> collapseSimilarChannelsChanges() const { return _collapseSimilarChannels.changes(); }
	[[nodiscard]] rpl::producer<bool> hideSimilarChannelsValue() const { return _hideSimilarChannels.value(); }
	[[nodiscard]] rpl::producer<bool> hideSimilarChannelsChanges() const { return _hideSimilarChannels.changes(); }
	[[nodiscard]] rpl::producer<int> messageBubbleRadiusValue() const { return _messageBubbleRadius.value(); }
	[[nodiscard]] rpl::producer<int> messageBubbleRadiusChanges() const { return _messageBubbleRadius.changes(); }
	[[nodiscard]] rpl::producer<bool> disableOpenLinkWarningValue() const { return _disableOpenLinkWarning.value(); }
	[[nodiscard]] rpl::producer<bool> disableOpenLinkWarningChanges() const { return _disableOpenLinkWarning.changes(); }
	[[nodiscard]] rpl::producer<double> wideMultiplierValue() const { return _wideMultiplier.value(); }
	[[nodiscard]] rpl::producer<double> wideMultiplierChanges() const { return _wideMultiplier.changes(); }
	[[nodiscard]] rpl::producer<bool> spoofWebviewAsAndroidValue() const { return _spoofWebviewAsAndroid.value(); }
	[[nodiscard]] rpl::producer<bool> spoofWebviewAsAndroidChanges() const { return _spoofWebviewAsAndroid.changes(); }
	[[nodiscard]] rpl::producer<bool> increaseWebviewHeightValue() const { return _increaseWebviewHeight.value(); }
	[[nodiscard]] rpl::producer<bool> increaseWebviewHeightChanges() const { return _increaseWebviewHeight.changes(); }
	[[nodiscard]] rpl::producer<bool> increaseWebviewWidthValue() const { return _increaseWebviewWidth.value(); }
	[[nodiscard]] rpl::producer<bool> increaseWebviewWidthChanges() const { return _increaseWebviewWidth.changes(); }
	[[nodiscard]] rpl::producer<bool> materialSwitchesValue() const { return _materialSwitches.value(); }
	[[nodiscard]] rpl::producer<bool> materialSwitchesChanges() const { return _materialSwitches.changes(); }
	[[nodiscard]] rpl::producer<bool> removeMessageTailValue() const { return _removeMessageTail.value(); }
	[[nodiscard]] rpl::producer<bool> removeMessageTailChanges() const { return _removeMessageTail.changes(); }
	[[nodiscard]] rpl::producer<bool> disableNotificationsDelayValue() const { return _disableNotificationsDelay.value(); }
	[[nodiscard]] rpl::producer<bool> disableNotificationsDelayChanges() const { return _disableNotificationsDelay.changes(); }
	[[nodiscard]] rpl::producer<bool> localPremiumValue() const { return _localPremium.value(); }
	[[nodiscard]] rpl::producer<bool> localPremiumChanges() const { return _localPremium.changes(); }
	[[nodiscard]] rpl::producer<bool> showChannelReactionsValue() const { return _showChannelReactions.value(); }
	[[nodiscard]] rpl::producer<bool> showChannelReactionsChanges() const { return _showChannelReactions.changes(); }
	[[nodiscard]] rpl::producer<bool> showGroupReactionsValue() const { return _showGroupReactions.value(); }
	[[nodiscard]] rpl::producer<bool> showGroupReactionsChanges() const { return _showGroupReactions.changes(); }
	[[nodiscard]] rpl::producer<bool> showPrivateChatReactionsValue() const { return _showPrivateChatReactions.value(); }
	[[nodiscard]] rpl::producer<bool> showPrivateChatReactionsChanges() const { return _showPrivateChatReactions.changes(); }
	[[nodiscard]] rpl::producer<QString> appIconValue() const { return _appIcon.value(); }
	[[nodiscard]] rpl::producer<QString> appIconChanges() const { return _appIcon.changes(); }
	[[nodiscard]] rpl::producer<bool> simpleQuotesAndRepliesValue() const { return _simpleQuotesAndReplies.value(); }
	[[nodiscard]] rpl::producer<bool> simpleQuotesAndRepliesChanges() const { return _simpleQuotesAndReplies.changes(); }
	[[nodiscard]] rpl::producer<bool> hideFastShareValue() const { return _hideFastShare.value(); }
	[[nodiscard]] rpl::producer<bool> hideFastShareChanges() const { return _hideFastShare.changes(); }
	[[nodiscard]] rpl::producer<bool> replaceBottomInfoWithIconsValue() const { return _replaceBottomInfoWithIcons.value(); }
	[[nodiscard]] rpl::producer<bool> replaceBottomInfoWithIconsChanges() const { return _replaceBottomInfoWithIcons.changes(); }
	[[nodiscard]] rpl::producer<QString> deletedMarkValue() const { return _deletedMark.value(); }
	[[nodiscard]] rpl::producer<QString> deletedMarkChanges() const { return _deletedMark.changes(); }
	[[nodiscard]] rpl::producer<QString> editedMarkValue() const;
	[[nodiscard]] rpl::producer<QString> editedMarkChanges() const { return _editedMark.changes(); }
	[[nodiscard]] rpl::producer<bool> unlimitedRecentStickersValue() const { return _unlimitedRecentStickers.value(); }
	[[nodiscard]] rpl::producer<bool> unlimitedRecentStickersChanges() const { return _unlimitedRecentStickers.changes(); }
	[[nodiscard]] rpl::producer<bool> unlimitedFavedStickersValue() const { return _unlimitedFavedStickers.value(); }
	[[nodiscard]] rpl::producer<bool> unlimitedFavedStickersChanges() const { return _unlimitedFavedStickers.changes(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showReactionsPanelInContextMenuValue() const { return _showReactionsPanelInContextMenu.value(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showReactionsPanelInContextMenuChanges() const { return _showReactionsPanelInContextMenu.changes(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showViewsPanelInContextMenuValue() const { return _showViewsPanelInContextMenu.value(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showViewsPanelInContextMenuChanges() const { return _showViewsPanelInContextMenu.changes(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showHideMessageInContextMenuValue() const { return _showHideMessageInContextMenu.value(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showHideMessageInContextMenuChanges() const { return _showHideMessageInContextMenu.changes(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showUserMessagesInContextMenuValue() const { return _showUserMessagesInContextMenu.value(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showUserMessagesInContextMenuChanges() const { return _showUserMessagesInContextMenu.changes(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showMessageDetailsInContextMenuValue() const { return _showMessageDetailsInContextMenu.value(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showMessageDetailsInContextMenuChanges() const { return _showMessageDetailsInContextMenu.changes(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showRepeatMessageInContextMenuValue() const { return _showRepeatMessageInContextMenu.value(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showRepeatMessageInContextMenuChanges() const { return _showRepeatMessageInContextMenu.changes(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showAddFilterInContextMenuValue() const { return _showAddFilterInContextMenu.value(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showAddFilterInContextMenuChanges() const { return _showAddFilterInContextMenu.changes(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showTranslateInContextMenuValue() const { return _showTranslateInContextMenu.value(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showTranslateInContextMenuChanges() const { return _showTranslateInContextMenu.changes(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showEditsHistoryInContextMenuValue() const { return _showEditsHistoryInContextMenu.value(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showEditsHistoryInContextMenuChanges() const { return _showEditsHistoryInContextMenu.changes(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showReadUntilInContextMenuValue() const { return _showReadUntilInContextMenu.value(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showReadUntilInContextMenuChanges() const { return _showReadUntilInContextMenu.changes(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showExpireMediaInContextMenuValue() const { return _showExpireMediaInContextMenu.value(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showExpireMediaInContextMenuChanges() const { return _showExpireMediaInContextMenu.changes(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showForwardVariantsInContextMenuValue() const { return _showForwardVariantsInContextMenu.value(); }
	[[nodiscard]] rpl::producer<ContextMenuVisibility> showForwardVariantsInContextMenuChanges() const { return _showForwardVariantsInContextMenu.changes(); }
	[[nodiscard]] rpl::producer<bool> showAttachButtonInMessageFieldValue() const { return _showAttachButtonInMessageField.value(); }
	[[nodiscard]] rpl::producer<bool> showAttachButtonInMessageFieldChanges() const { return _showAttachButtonInMessageField.changes(); }
	[[nodiscard]] rpl::producer<bool> showCommandsButtonInMessageFieldValue() const { return _showCommandsButtonInMessageField.value(); }
	[[nodiscard]] rpl::producer<bool> showCommandsButtonInMessageFieldChanges() const { return _showCommandsButtonInMessageField.changes(); }
	[[nodiscard]] rpl::producer<bool> showEmojiButtonInMessageFieldValue() const { return _showEmojiButtonInMessageField.value(); }
	[[nodiscard]] rpl::producer<bool> showEmojiButtonInMessageFieldChanges() const { return _showEmojiButtonInMessageField.changes(); }
	[[nodiscard]] rpl::producer<bool> showMicrophoneButtonInMessageFieldValue() const { return _showMicrophoneButtonInMessageField.value(); }
	[[nodiscard]] rpl::producer<bool> showMicrophoneButtonInMessageFieldChanges() const { return _showMicrophoneButtonInMessageField.changes(); }
	[[nodiscard]] rpl::producer<bool> showAutoDeleteButtonInMessageFieldValue() const { return _showAutoDeleteButtonInMessageField.value(); }
	[[nodiscard]] rpl::producer<bool> showAutoDeleteButtonInMessageFieldChanges() const { return _showAutoDeleteButtonInMessageField.changes(); }
	[[nodiscard]] rpl::producer<bool> showGiftButtonInMessageFieldValue() const { return _showGiftButtonInMessageField.value(); }
	[[nodiscard]] rpl::producer<bool> showGiftButtonInMessageFieldChanges() const { return _showGiftButtonInMessageField.changes(); }
	[[nodiscard]] rpl::producer<bool> showAiEditorButtonInMessageFieldValue() const { return _showAiEditorButtonInMessageField.value(); }
	[[nodiscard]] rpl::producer<bool> showAiEditorButtonInMessageFieldChanges() const { return _showAiEditorButtonInMessageField.changes(); }
	[[nodiscard]] rpl::producer<bool> showAttachPopupValue() const { return _showAttachPopup.value(); }
	[[nodiscard]] rpl::producer<bool> showAttachPopupChanges() const { return _showAttachPopup.changes(); }
	[[nodiscard]] rpl::producer<bool> showEmojiPopupValue() const { return _showEmojiPopup.value(); }
	[[nodiscard]] rpl::producer<bool> showEmojiPopupChanges() const { return _showEmojiPopup.changes(); }
	[[nodiscard]] rpl::producer<bool> showMyProfileInDrawerValue() const { return _showMyProfileInDrawer.value(); }
	[[nodiscard]] rpl::producer<bool> showMyProfileInDrawerChanges() const { return _showMyProfileInDrawer.changes(); }
	[[nodiscard]] rpl::producer<bool> showBotsInDrawerValue() const { return _showBotsInDrawer.value(); }
	[[nodiscard]] rpl::producer<bool> showBotsInDrawerChanges() const { return _showBotsInDrawer.changes(); }
	[[nodiscard]] rpl::producer<bool> showNewGroupInDrawerValue() const { return _showNewGroupInDrawer.value(); }
	[[nodiscard]] rpl::producer<bool> showNewGroupInDrawerChanges() const { return _showNewGroupInDrawer.changes(); }
	[[nodiscard]] rpl::producer<bool> showNewChannelInDrawerValue() const { return _showNewChannelInDrawer.value(); }
	[[nodiscard]] rpl::producer<bool> showNewChannelInDrawerChanges() const { return _showNewChannelInDrawer.changes(); }
	[[nodiscard]] rpl::producer<bool> showContactsInDrawerValue() const { return _showContactsInDrawer.value(); }
	[[nodiscard]] rpl::producer<bool> showContactsInDrawerChanges() const { return _showContactsInDrawer.changes(); }
	[[nodiscard]] rpl::producer<bool> showCallsInDrawerValue() const { return _showCallsInDrawer.value(); }
	[[nodiscard]] rpl::producer<bool> showCallsInDrawerChanges() const { return _showCallsInDrawer.changes(); }
	[[nodiscard]] rpl::producer<bool> showSavedMessagesInDrawerValue() const { return _showSavedMessagesInDrawer.value(); }
	[[nodiscard]] rpl::producer<bool> showSavedMessagesInDrawerChanges() const { return _showSavedMessagesInDrawer.changes(); }
	[[nodiscard]] rpl::producer<bool> showLReadToggleInDrawerValue() const { return _showLReadToggleInDrawer.value(); }
	[[nodiscard]] rpl::producer<bool> showLReadToggleInDrawerChanges() const { return _showLReadToggleInDrawer.changes(); }
	[[nodiscard]] rpl::producer<bool> showSReadToggleInDrawerValue() const { return _showSReadToggleInDrawer.value(); }
	[[nodiscard]] rpl::producer<bool> showSReadToggleInDrawerChanges() const { return _showSReadToggleInDrawer.changes(); }
	[[nodiscard]] rpl::producer<bool> showNightModeToggleInDrawerValue() const { return _showNightModeToggleInDrawer.value(); }
	[[nodiscard]] rpl::producer<bool> showNightModeToggleInDrawerChanges() const { return _showNightModeToggleInDrawer.changes(); }
	[[nodiscard]] rpl::producer<bool> showGhostToggleInDrawerValue() const { return _showGhostToggleInDrawer.value(); }
	[[nodiscard]] rpl::producer<bool> showGhostToggleInDrawerChanges() const { return _showGhostToggleInDrawer.changes(); }
	[[nodiscard]] rpl::producer<bool> showStreamerToggleInDrawerValue() const { return _showStreamerToggleInDrawer.value(); }
	[[nodiscard]] rpl::producer<bool> showStreamerToggleInDrawerChanges() const { return _showStreamerToggleInDrawer.changes(); }
	[[nodiscard]] rpl::producer<bool> showGhostToggleInTrayValue() const { return _showGhostToggleInTray.value(); }
	[[nodiscard]] rpl::producer<bool> showGhostToggleInTrayChanges() const { return _showGhostToggleInTray.changes(); }
	[[nodiscard]] rpl::producer<bool> showStreamerToggleInTrayValue() const { return _showStreamerToggleInTray.value(); }
	[[nodiscard]] rpl::producer<bool> showStreamerToggleInTrayChanges() const { return _showStreamerToggleInTray.changes(); }
	[[nodiscard]] rpl::producer<QString> monoFontValue() const { return _monoFont.value(); }
	[[nodiscard]] rpl::producer<QString> monoFontChanges() const { return _monoFont.changes(); }
	[[nodiscard]] rpl::producer<bool> hideNotificationCountersValue() const { return _hideNotificationCounters.value(); }
	[[nodiscard]] rpl::producer<bool> hideNotificationCountersChanges() const { return _hideNotificationCounters.changes(); }
	[[nodiscard]] rpl::producer<bool> hideNotificationBadgeValue() const { return _hideNotificationBadge.value(); }
	[[nodiscard]] rpl::producer<bool> hideNotificationBadgeChanges() const { return _hideNotificationBadge.changes(); }
	[[nodiscard]] rpl::producer<bool> hideAllChatsFolderValue() const { return _hideAllChatsFolder.value(); }
	[[nodiscard]] rpl::producer<bool> hideAllChatsFolderChanges() const { return _hideAllChatsFolder.changes(); }
	[[nodiscard]] rpl::producer<ChannelBottomButton> channelBottomButtonValue() const { return _channelBottomButton.value(); }
	[[nodiscard]] rpl::producer<ChannelBottomButton> channelBottomButtonChanges() const { return _channelBottomButton.changes(); }
	[[nodiscard]] rpl::producer<bool> quickAdminShortcutsValue() const { return _quickAdminShortcuts.value(); }
	[[nodiscard]] rpl::producer<bool> quickAdminShortcutsChanges() const { return _quickAdminShortcuts.changes(); }
	[[nodiscard]] rpl::producer<bool> disableGreetingStickerValue() const { return _disableGreetingSticker.value(); }
	[[nodiscard]] rpl::producer<bool> disableGreetingStickerChanges() const { return _disableGreetingSticker.changes(); }
	[[nodiscard]] rpl::producer<PeerIdDisplay> showPeerIdValue() const { return _showPeerId.value(); }
	[[nodiscard]] rpl::producer<PeerIdDisplay> showPeerIdChanges() const { return _showPeerId.changes(); }
	[[nodiscard]] rpl::producer<bool> showMessageSecondsValue() const { return _showMessageSeconds.value(); }
	[[nodiscard]] rpl::producer<bool> showMessageSecondsChanges() const { return _showMessageSeconds.changes(); }
	[[nodiscard]] rpl::producer<bool> showLastSeenSecondsValue() const { return _showLastSeenSeconds.value(); }
	[[nodiscard]] rpl::producer<bool> showLastSeenSecondsChanges() const { return _showLastSeenSeconds.changes(); }
	[[nodiscard]] rpl::producer<bool> showMessageShotValue() const { return _showMessageShot.value(); }
	[[nodiscard]] rpl::producer<bool> showMessageShotChanges() const { return _showMessageShot.changes(); }
	[[nodiscard]] rpl::producer<bool> compactSelectionToolbarValue() const { return _compactSelectionToolbar.value(); }
	[[nodiscard]] rpl::producer<bool> compactSelectionToolbarChanges() const { return _compactSelectionToolbar.changes(); }
	[[nodiscard]] rpl::producer<bool> filterZalgoValue() const { return _filterZalgo.value(); }
	[[nodiscard]] rpl::producer<bool> filterZalgoChanges() const { return _filterZalgo.changes(); }
	[[nodiscard]] rpl::producer<bool> stickerConfirmationValue() const { return _stickerConfirmation.value(); }
	[[nodiscard]] rpl::producer<bool> stickerConfirmationChanges() const { return _stickerConfirmation.changes(); }
	[[nodiscard]] rpl::producer<bool> gifConfirmationValue() const { return _gifConfirmation.value(); }
	[[nodiscard]] rpl::producer<bool> gifConfirmationChanges() const { return _gifConfirmation.changes(); }
	[[nodiscard]] rpl::producer<bool> voiceConfirmationValue() const { return _voiceConfirmation.value(); }
	[[nodiscard]] rpl::producer<bool> voiceConfirmationChanges() const { return _voiceConfirmation.changes(); }
	[[nodiscard]] rpl::producer<bool> roundConfirmationValue() const { return _roundConfirmation.value(); }
	[[nodiscard]] rpl::producer<bool> roundConfirmationChanges() const { return _roundConfirmation.changes(); }
	[[nodiscard]] rpl::producer<TranslationProvider> translationProviderValue() const { return _translationProvider.value(); }
	[[nodiscard]] rpl::producer<TranslationProvider> translationProviderChanges() const { return _translationProvider.changes(); }
	[[nodiscard]] rpl::producer<WebSocketTransport> webSocketTransportValue() const { return _webSocketTransport.value(); }
	[[nodiscard]] rpl::producer<WebSocketTransport> webSocketTransportChanges() const { return _webSocketTransport.changes(); }
	[[nodiscard]] rpl::producer<bool> webAppProxyBypassValue() const { return _webAppProxyBypass.value(); }
	[[nodiscard]] rpl::producer<bool> webAppProxyBypassChanges() const { return _webAppProxyBypass.changes(); }
	[[nodiscard]] rpl::producer<bool> funStatEnabledValue() const { return _funStatEnabled.value(); }
	[[nodiscard]] rpl::producer<bool> funStatEnabledChanges() const { return _funStatEnabled.changes(); }
	[[nodiscard]] rpl::producer<QString> funStatApiKeyValue() const { return _funStatApiKey.value(); }
	[[nodiscard]] rpl::producer<QString> funStatApiKeyChanges() const { return _funStatApiKey.changes(); }
	[[nodiscard]] rpl::producer<QString> funStatBaseUrlValue() const { return _funStatBaseUrl.value(); }
	[[nodiscard]] rpl::producer<bool> funStatActiveValue() const;
	[[nodiscard]] rpl::producer<bool> adaptiveCoverColorValue() const { return _adaptiveCoverColor.value(); }
	[[nodiscard]] rpl::producer<bool> adaptiveCoverColorChanges() const { return _adaptiveCoverColor.changes(); }
	[[nodiscard]] rpl::producer<bool> improveLinkPreviewsValue() const { return _improveLinkPreviews.value(); }
	[[nodiscard]] rpl::producer<bool> improveLinkPreviewsChanges() const { return _improveLinkPreviews.changes(); }
	[[nodiscard]] rpl::producer<bool> crashReportingValue() const { return _crashReporting.value(); }
	[[nodiscard]] rpl::producer<bool> crashReportingChanges() const { return _crashReporting.changes(); }
	[[nodiscard]] rpl::producer<int> avatarCornersValue() const { return _avatarCorners.value(); }
	[[nodiscard]] rpl::producer<int> avatarCornersChanges() const { return _avatarCorners.changes(); }
	[[nodiscard]] rpl::producer<bool> singleCornerRadiusValue() const { return _singleCornerRadius.value(); }
	[[nodiscard]] rpl::producer<bool> singleCornerRadiusChanges() const { return _singleCornerRadius.changes(); }
	[[nodiscard]] rpl::producer<bool> streamerModeValue() const { return _streamerMode.value(); }
	[[nodiscard]] rpl::producer<bool> streamerModeChanges() const { return _streamerMode.changes(); }

	friend void to_json(nlohmann::json &j, const LuxurySettings &s);
	friend void from_json(const nlohmann::json &j, LuxurySettings &s);

private:
	LuxurySettings();

	[[nodiscard]] uint64 getOverriddenGhostUserId(uint64 userId) const { return _useGlobalGhostMode.current() ? 0 : userId; }

	// Hands the mode to MTP, forgets learned routes and reconnects every account.
	void applyWebSocketTransport() const;

	rpl::variable<bool> _saveDeletedMessages = true;
	rpl::variable<bool> _saveDeletedMessagesEvenWhenLocked = true;
	rpl::variable<bool> _trackOnlineHistory = false;
	rpl::variable<bool> _trackOnlineEvenWhenLocked = true;
	rpl::variable<bool> _disableChatSelectionLimit = false;
	rpl::variable<bool> _saveMessagesHistory = true;
	rpl::variable<bool> _saveForBots = false;
	std::unordered_set<int64> _shadowBanIds;
	std::unordered_set<int64> _watchedDialogs;
	rpl::variable<bool> _filtersEnabled = false;
	rpl::variable<bool> _filtersEnabledInChats = false;
	rpl::variable<bool> _hideFromBlocked = false;
	rpl::variable<bool> _semiTransparentDeletedMessages = false;
	rpl::variable<bool> _disableAds = true;
	rpl::variable<bool> _disableStories = false;
	rpl::variable<bool> _disableCustomBackgrounds = false;
	rpl::variable<bool> _showOnlyAddedEmojisAndStickers = false;
	rpl::variable<bool> _collapseSimilarChannels = true;
	rpl::variable<bool> _hideSimilarChannels = false;
	rpl::variable<int> _messageBubbleRadius = 16;
	rpl::variable<bool> _disableOpenLinkWarning = false;
	rpl::variable<double> _wideMultiplier = 1.0;
	rpl::variable<bool> _spoofWebviewAsAndroid = false;
	rpl::variable<bool> _increaseWebviewHeight = false;
	rpl::variable<bool> _increaseWebviewWidth = false;
	rpl::variable<bool> _materialSwitches = true;
	rpl::variable<bool> _removeMessageTail = false;
	rpl::variable<bool> _disableNotificationsDelay = false;
	rpl::variable<bool> _localPremium = false;
	rpl::variable<bool> _showChannelReactions = true;
	rpl::variable<bool> _showGroupReactions = true;
	rpl::variable<bool> _showPrivateChatReactions = true;
	rpl::variable<QString> _appIcon;
	rpl::variable<bool> _simpleQuotesAndReplies = false;
	rpl::variable<bool> _hideFastShare = false;
	rpl::variable<bool> _replaceBottomInfoWithIcons = true;
	rpl::variable<QString> _deletedMark = QString::fromUtf8("🧹");
	rpl::variable<QString> _editedMark; // Empty follows the interface language.
	rpl::variable<bool> _unlimitedRecentStickers = false;
	rpl::variable<bool> _unlimitedFavedStickers = false;
	rpl::variable<ContextMenuVisibility> _showReactionsPanelInContextMenu = ContextMenuVisibility::Visible;
	rpl::variable<ContextMenuVisibility> _showViewsPanelInContextMenu = ContextMenuVisibility::Visible;
	rpl::variable<ContextMenuVisibility> _showHideMessageInContextMenu = ContextMenuVisibility::Hidden;
	rpl::variable<ContextMenuVisibility> _showUserMessagesInContextMenu = ContextMenuVisibility::VisibleWithModifier;
	rpl::variable<ContextMenuVisibility> _showMessageDetailsInContextMenu = ContextMenuVisibility::VisibleWithModifier;
	rpl::variable<ContextMenuVisibility> _showRepeatMessageInContextMenu = ContextMenuVisibility::Hidden;
	rpl::variable<ContextMenuVisibility> _showAddFilterInContextMenu = ContextMenuVisibility::Visible;
	rpl::variable<ContextMenuVisibility> _showTranslateInContextMenu = ContextMenuVisibility::Visible;
	rpl::variable<ContextMenuVisibility> _showEditsHistoryInContextMenu = ContextMenuVisibility::Visible;
	rpl::variable<ContextMenuVisibility> _showReadUntilInContextMenu = ContextMenuVisibility::Visible;
	rpl::variable<ContextMenuVisibility> _showExpireMediaInContextMenu = ContextMenuVisibility::Visible;
	rpl::variable<ContextMenuVisibility> _showForwardVariantsInContextMenu = ContextMenuVisibility::Visible;
	rpl::variable<bool> _showAttachButtonInMessageField = true;
	rpl::variable<bool> _showCommandsButtonInMessageField = true;
	rpl::variable<bool> _showEmojiButtonInMessageField = true;
	rpl::variable<bool> _showMicrophoneButtonInMessageField = true;
	rpl::variable<bool> _showAutoDeleteButtonInMessageField = true;
	rpl::variable<bool> _showGiftButtonInMessageField = true;
	rpl::variable<bool> _showAiEditorButtonInMessageField = true;
	rpl::variable<bool> _showAttachPopup = true;
	rpl::variable<bool> _showEmojiPopup = true;
	rpl::variable<bool> _showMyProfileInDrawer = true;
	rpl::variable<bool> _showBotsInDrawer = true;
	rpl::variable<bool> _showNewGroupInDrawer = true;
	rpl::variable<bool> _showNewChannelInDrawer = true;
	rpl::variable<bool> _showContactsInDrawer = true;
	rpl::variable<bool> _showCallsInDrawer = true;
	rpl::variable<bool> _showSavedMessagesInDrawer = true;
	rpl::variable<bool> _showLReadToggleInDrawer = false;
	rpl::variable<bool> _showSReadToggleInDrawer = true;
	rpl::variable<bool> _showNightModeToggleInDrawer = true;
	rpl::variable<bool> _showGhostToggleInDrawer = true;
	rpl::variable<bool> _showStreamerToggleInDrawer = false;
	rpl::variable<bool> _showGhostToggleInTray = true;
	rpl::variable<bool> _showStreamerToggleInTray = false;
	rpl::variable<bool> _hidePremiumStatuses = false;
	rpl::variable<QString> _monoFont;
	rpl::variable<bool> _hideNotificationCounters = false;
	rpl::variable<bool> _hideNotificationBadge = false;
	rpl::variable<bool> _hideAllChatsFolder = false;
	rpl::variable<ChannelBottomButton> _channelBottomButton = ChannelBottomButton::DiscussWithFallback;
	rpl::variable<bool> _quickAdminShortcuts = true;
	rpl::variable<bool> _disableGreetingSticker = false;
	rpl::variable<PeerIdDisplay> _showPeerId = PeerIdDisplay::BotApi;
	rpl::variable<bool> _showMessageSeconds = false;
	rpl::variable<bool> _showLastSeenSeconds = false;
	rpl::variable<bool> _showMessageShot = true;
	rpl::variable<bool> _compactSelectionToolbar = true;
	rpl::variable<bool> _filterZalgo = false;
	rpl::variable<bool> _stickerConfirmation = false;
	rpl::variable<bool> _gifConfirmation = false;
	rpl::variable<bool> _voiceConfirmation = false;
	rpl::variable<bool> _roundConfirmation = false;
	rpl::variable<TranslationProvider> _translationProvider = TranslationProvider::Telegram;
	rpl::variable<WebSocketTransport> _webSocketTransport = WebSocketTransport::Auto;
	rpl::variable<bool> _webAppProxyBypass = true;
	rpl::variable<bool> _funStatEnabled = false;
	rpl::variable<QString> _funStatApiKey;
	rpl::variable<QString> _funStatBaseUrl = QString::fromLatin1("http://fun-stat-bot.net");
	rpl::variable<bool> _adaptiveCoverColor = true;
	rpl::variable<bool> _improveLinkPreviews = false;
	rpl::variable<bool> _crashReporting = true;
	rpl::variable<int> _avatarCorners = 23;
	rpl::variable<int> _menuRadius = LuxuryUiSettings::kDefaultMenuRadius;
	rpl::variable<bool> _singleCornerRadius = false;
	rpl::variable<bool> _streamerMode = false;

	rpl::variable<bool> _useGlobalGhostMode = true;
	std::map<uint64, std::unique_ptr<GhostModeAccountSettings>> _ghostAccounts;

	MessageShotSettings _messageShotSettings;
};

void to_json(nlohmann::json &j, const LuxurySettings &s);
void from_json(const nlohmann::json &j, LuxurySettings &s);

namespace Lang {
class Instance;
} // namespace Lang

namespace LuxuryRussian {

// Applies the Russian overlay for settings-visible luxury_* keys when the
// switched-to language is Russian. No-op for every other language.
void applyIfRussian(not_null<Lang::Instance*> instance, const QString &id);

} // namespace LuxuryRussian
