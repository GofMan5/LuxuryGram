/*
This file is part of LuxuryGram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#pragma once

#include <cstdint>
#include <optional>
#include <string>
#include <vector>

namespace Luxury::FunStat {

struct ApiMeta {
	bool hasEnvelope = false;
	bool success = true;
	bool fromCache = false;
	int64_t fetchedAtMs = 0;
	std::optional<double> requestCost;
	std::optional<double> currentBalance;
	std::string errorMessage;
};

struct ChatRef {
	int64_t id = 0;
	std::string title;
	std::string username;
	std::string link;
	bool isPrivate = false;
	bool isChannel = false;
};

struct UserStatsMin {
	int64_t id = 0;
	std::string firstName;
	std::string lastName;
	bool isBot = false;
	bool isActive = false;
	std::string firstMsgDate;
	std::string lastMsgDate;
	int64_t totalMsgCount = 0;
	int64_t msgInGroupsCount = 0;
	int64_t admInGroups = 0;
	int64_t usernamesCount = 0;
	int64_t namesCount = 0;
	int64_t totalGroups = 0;
};

struct UserReputation {
	int64_t userId = 0;
	int64_t numVotes = 0;
	std::string reputationCode;
	double bayesianAverage = 0.0;
	double simpleAverage = 0.0;
	int64_t positiveCount = 0;
	int64_t negativeCount = 0;
	int64_t anonVotesCount = 0;
	int64_t reviewCount = 0;
	std::string firstTime;
	std::string lastTime;
	std::string reputationName;
};

struct UserStatsFull {
	UserStatsMin min;
	bool isCyrillicPrimary = false;
	std::string langCode;
	double uniquePercent = 0.0;
	int64_t circleCount = 0;
	int64_t voiceCount = 0;
	double replyPercent = 0.0;
	double mediaPercent = 0.0;
	double linkPercent = 0.0;
	std::optional<ChatRef> favoriteChat;
	std::string mediaUsageSummary;
	double starsVal = 0.0;
	int starsLevel = 0;
	int64_t personalChannelId = 0;
	int64_t giftCount = 0;
	int birthDay = 0;
	int birthMonth = 0;
	int birthYear = 0;
	std::string about;
};

struct HistoryEntry {
	std::string value;
	std::string dateTime;
};

struct UserGroupEntry {
	ChatRef chat;
	int64_t lastMessageId = 0;
	int64_t messagesCount = 0;
	std::string firstMessage;
	std::string lastMessage;
	bool isAdmin = false;
	bool isLeft = false;
};

struct UserMessageEntry {
	int64_t messageId = 0;
	int64_t replyToMessageId = 0;
	std::string date;
	int mediaCode = 0;
	std::string mediaName;
	std::string text;
	ChatRef group;
};

struct PagingInfo {
	int64_t total = 0;
	int currentPage = 1;
	int pageSize = 20;
	int totalPages = 1;
};

struct PagedMessages {
	PagingInfo paging;
	std::vector<UserMessageEntry> items;
};

struct GiftRelationEntry {
	std::string lastGiftDate;
	int64_t fromUserId = 0;
	std::string fromFirstName;
	std::string fromLastName;
	std::string fromUsername;
	int64_t toUserId = 0;
	std::string toFirstName;
	std::string toLastName;
	std::string toUsername;
};

struct StickerPackEntry {
	int64_t stickerSetId = 0;
	std::string lastSeen;
	std::string minSeen;
	bool resolved = false;
	std::string title;
	std::string shortName;
	int64_t stickersCount = 0;
};

struct CommonGroupStatEntry {
	int64_t userId = 0;
	int64_t commonGroups = 0;
	std::string firstName;
	std::string lastName;
	std::string username;
	bool isUserActive = false;
};

struct UsernameUsageInfo {
	std::vector<std::string> actualUsers;
	std::vector<std::string> pastUsers;
	std::vector<std::string> actualGroupsOrChannels;
	std::vector<std::string> mentions;
};

struct GroupInfo {
	ChatRef chat;
	std::optional<int64_t> membersCount;
	std::optional<int64_t> messagesCount;
	std::optional<int64_t> todayMessagesCount;
	std::optional<int64_t> todayUsersCount;
	std::string todayStatSummary;
	std::string description;
};

struct GroupMemberEntry {
	int64_t id = 0;
	std::string username;
	std::string name;
	std::string firstName;
	std::string lastName;
	bool isAdmin = false;
	bool isActive = false;
	int64_t todayMsg = 0;
	bool hasPremium = false;
	bool hasPhoto = false;
	int dcId = 0;
};

struct TextSearchItem {
	int64_t messageId = 0;
	int64_t userId = 0;
	std::string date;
	std::string name;
	std::string username;
	bool isActive = false;
	ChatRef group;
	std::string text;
};

struct PagedTextSearch {
	PagingInfo paging;
	std::vector<TextSearchItem> items;
};

template <typename T>
struct ApiResult {
	bool ok = false;
	int httpStatus = 0;
	ApiMeta meta;
	T data{};
};

} // namespace Luxury::FunStat
