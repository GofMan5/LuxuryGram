/*
This file is part of LuxuryGram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#pragma once

#include "base/timer.h"
#include "luxury/features/funstat/funstat_types.h"
#include "rpl/event_stream.h"
#include "rpl/lifetime.h"
#include "rpl/producer.h"
#include "rpl/variable.h"

#include <QtCore/QByteArray>
#include <QtCore/QObject>
#include <QtCore/QString>

#include <functional>
#include <map>
#include <memory>
#include <optional>
#include <vector>

class QNetworkAccessManager;

namespace Luxury::FunStat {

struct BalanceSnapshot {
	std::optional<double> amount;
	std::optional<double> lastCost;
	qint64 updatedAtMs = 0;
	bool syncing = false;

	friend inline bool operator==(
		const BalanceSnapshot &,
		const BalanceSnapshot &) = default;
};

struct CacheStats {
	int entryCount = 0;
	qint64 totalBytes = 0;

	friend inline bool operator==(
		const CacheStats &,
		const CacheStats &) = default;
};

class Client final : public QObject {
public:
	[[nodiscard]] static Client &Instance();

	[[nodiscard]] std::optional<double> lastBalance() const;
	[[nodiscard]] rpl::producer<std::optional<double>> lastBalanceValue() const;

	[[nodiscard]] BalanceSnapshot balanceSnapshot() const;
	[[nodiscard]] rpl::producer<BalanceSnapshot> balanceSnapshotValue() const;

	[[nodiscard]] CacheStats cacheStats() const;
	[[nodiscard]] rpl::producer<CacheStats> cacheStatsValue() const;
	[[nodiscard]] rpl::producer<> cacheChanges() const;

	void clearCache();
	void refreshBalance(std::function<void(bool ok)> callback = nullptr);

	// Synchronous cache lookups (return nullopt when missing or expired).
	[[nodiscard]] std::optional<ApiResult<UserStatsMin>> peekUserStatsMin(
		int64_t userId) const;
	[[nodiscard]] std::optional<ApiResult<UserReputation>> peekUserReputation(
		int64_t userId) const;
	[[nodiscard]] std::optional<ApiResult<UserStatsFull>> peekUserStatsFull(
		int64_t userId) const;
	[[nodiscard]] std::optional<ApiResult<std::vector<HistoryEntry>>> peekUserNames(
		int64_t userId) const;
	[[nodiscard]] std::optional<ApiResult<std::vector<HistoryEntry>>> peekUserUsernames(
		int64_t userId) const;
	[[nodiscard]] std::optional<ApiResult<std::vector<UserGroupEntry>>> peekUserGroups(
		int64_t userId) const;
	[[nodiscard]] std::optional<ApiResult<PagedMessages>> peekUserMessages(
		int64_t userId,
		std::optional<int64_t> groupId,
		const QString &textContains,
		int page,
		int pageSize) const;
	[[nodiscard]] std::optional<ApiResult<std::vector<GiftRelationEntry>>> peekUserGiftsRelation(
		int64_t userId,
		int page,
		int pageSize) const;
	[[nodiscard]] std::optional<ApiResult<std::vector<StickerPackEntry>>> peekUserStickers(
		int64_t userId) const;
	[[nodiscard]] std::optional<ApiResult<std::vector<CommonGroupStatEntry>>> peekUserCommonGroupsStat(
		int64_t userId) const;
	[[nodiscard]] std::optional<ApiResult<UsernameUsageInfo>> peekUsernameUsage(
		const QString &username) const;
	[[nodiscard]] std::optional<ApiResult<GroupInfo>> peekGroupInfo(
		int64_t groupId) const;
	[[nodiscard]] std::optional<ApiResult<std::vector<GroupMemberEntry>>> peekGroupMembers(
		int64_t groupId) const;

	// Free endpoints (safe for automatic profile summary).
	void fetchUserStatsMin(
		int64_t userId,
		std::function<void(ApiResult<UserStatsMin>)> callback,
		bool forceRefresh = false);
	void fetchUserReputation(
		int64_t userId,
		std::function<void(ApiResult<UserReputation>)> callback,
		bool forceRefresh = false);
	void fetchUserGroupsCount(
		int64_t userId,
		std::function<void(ApiResult<int64_t>)> callback,
		bool forceRefresh = false);
	void testApiKey(
		const QString &apiKey,
		const QString &baseUrl,
		std::function<void(ApiResult<UserStatsMin>)> callback);

	// Paid endpoints (triggered ONLY on explicit user click).
	void fetchUserStatsFull(
		int64_t userId,
		std::function<void(ApiResult<UserStatsFull>)> callback,
		bool forceRefresh = false);
	void fetchUserNames(
		int64_t userId,
		std::function<void(ApiResult<std::vector<HistoryEntry>>)> callback,
		bool forceRefresh = false);
	void fetchUserUsernames(
		int64_t userId,
		std::function<void(ApiResult<std::vector<HistoryEntry>>)> callback,
		bool forceRefresh = false);
	void fetchUserGroups(
		int64_t userId,
		std::function<void(ApiResult<std::vector<UserGroupEntry>>)> callback,
		bool forceRefresh = false);
	void fetchUserMessages(
		int64_t userId,
		std::optional<int64_t> groupId,
		const QString &textContains,
		int page,
		int pageSize,
		std::function<void(ApiResult<PagedMessages>)> callback,
		bool forceRefresh = false);
	void fetchUserGiftsRelation(
		int64_t userId,
		int page,
		int pageSize,
		std::function<void(ApiResult<std::vector<GiftRelationEntry>>)> callback,
		bool forceRefresh = false);
	void fetchUserStickers(
		int64_t userId,
		std::function<void(ApiResult<std::vector<StickerPackEntry>>)> callback,
		bool forceRefresh = false);
	void fetchUserCommonGroupsStat(
		int64_t userId,
		std::function<void(ApiResult<std::vector<CommonGroupStatEntry>>)> callback,
		bool forceRefresh = false);
	void fetchUsernameUsage(
		const QString &username,
		std::function<void(ApiResult<UsernameUsageInfo>)> callback,
		bool forceRefresh = false);

	void fetchGroupInfo(
		int64_t groupId,
		std::function<void(ApiResult<GroupInfo>)> callback,
		bool forceRefresh = false);
	void fetchGroupMembers(
		int64_t groupId,
		std::function<void(ApiResult<std::vector<GroupMemberEntry>>)> callback,
		bool forceRefresh = false);

	void fetchTextSearch(
		const QString &input,
		int page,
		int pageSize,
		std::function<void(ApiResult<PagedTextSearch>)> callback,
		bool forceRefresh = false);

	Client(const Client &) = delete;
	Client &operator=(const Client &) = delete;

private:
	struct CacheEntry {
		QByteArray body;
		int httpStatus = 0;
		qint64 fetchedAtMs = 0;
		qint64 expiresAtMs = 0;
	};

	using RawCallback = std::function<void(const QByteArray &, int, const QString &, qint64, bool)>;

	Client();
	~Client() override;

	[[nodiscard]] QString currentBaseUrl() const;
	[[nodiscard]] const CacheEntry *findValidCache(const QString &pathAndQuery) const;

	void loadDiskCache();
	void scheduleDiskSave();
	void writeDiskCacheNow();
	void updateCacheStatsAndNotify();
	void updateBalanceFromMeta(const ApiMeta &meta, qint64 timestampMs);

	void requestJson(
		const QString &pathAndQuery,
		qint64 cacheTtlMs,
		bool forceRefresh,
		RawCallback callback);
	void requestWithCredentials(
		const QString &pathAndQuery,
		const QString &apiKey,
		const QString &baseUrl,
		qint64 cacheTtlMs,
		bool forceRefresh,
		const QString &cacheKey,
		RawCallback callback);

	template <typename T, typename Parser>
	[[nodiscard]] std::optional<ApiResult<T>> peekTyped(
		const QString &pathAndQuery,
		Parser parser) const;

	template <typename T, typename Parser>
	void requestTyped(
		const QString &pathAndQuery,
		qint64 cacheTtlMs,
		bool forceRefresh,
		Parser parser,
		std::function<void(ApiResult<T>)> callback);

	std::unique_ptr<QNetworkAccessManager> _nam;
	std::map<QString, CacheEntry> _cache;
	std::map<QString, std::vector<RawCallback>> _inFlight;
	std::vector<std::function<void(bool)>> _balanceCallbacks;
	rpl::variable<BalanceSnapshot> _balance;
	rpl::variable<CacheStats> _cacheStats;
	rpl::event_stream<> _cacheChanges;
	QString _storedKeyFingerprint;
	base::Timer _saveTimer;
	rpl::lifetime _lifetime;

};

} // namespace Luxury::FunStat
