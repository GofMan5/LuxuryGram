/*
This file is part of LuxuryGram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#pragma once

#include "luxury/features/funstat/funstat_types.h"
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

class Client final : public QObject {
public:
	[[nodiscard]] static Client &Instance();

	[[nodiscard]] std::optional<double> lastBalance() const;
	[[nodiscard]] rpl::producer<std::optional<double>> lastBalanceValue() const;

	void clearCache();

	// Free endpoints (safe for automatic profile summary).
	void fetchUserStatsMin(
		int64_t userId,
		std::function<void(ApiResult<UserStatsMin>)> callback);
	void fetchUserReputation(
		int64_t userId,
		std::function<void(ApiResult<UserReputation>)> callback);
	void fetchUserGroupsCount(
		int64_t userId,
		std::function<void(ApiResult<int64_t>)> callback);
	void testApiKey(
		const QString &apiKey,
		const QString &baseUrl,
		std::function<void(ApiResult<UserStatsMin>)> callback);

	// Paid endpoints (triggered ONLY on explicit user click).
	void fetchUserStatsFull(
		int64_t userId,
		std::function<void(ApiResult<UserStatsFull>)> callback);
	void fetchUserNames(
		int64_t userId,
		std::function<void(ApiResult<std::vector<HistoryEntry>>)> callback);
	void fetchUserUsernames(
		int64_t userId,
		std::function<void(ApiResult<std::vector<HistoryEntry>>)> callback);
	void fetchUserGroups(
		int64_t userId,
		std::function<void(ApiResult<std::vector<UserGroupEntry>>)> callback);
	void fetchUserMessages(
		int64_t userId,
		std::optional<int64_t> groupId,
		const QString &textContains,
		int page,
		int pageSize,
		std::function<void(ApiResult<PagedMessages>)> callback);
	void fetchUserGiftsRelation(
		int64_t userId,
		int page,
		int pageSize,
		std::function<void(ApiResult<std::vector<GiftRelationEntry>>)> callback);
	void fetchUserStickers(
		int64_t userId,
		std::function<void(ApiResult<std::vector<StickerPackEntry>>)> callback);
	void fetchUserCommonGroupsStat(
		int64_t userId,
		std::function<void(ApiResult<std::vector<CommonGroupStatEntry>>)> callback);
	void fetchUsernameUsage(
		const QString &username,
		std::function<void(ApiResult<UsernameUsageInfo>)> callback);

	void fetchGroupInfo(
		int64_t groupId,
		std::function<void(ApiResult<GroupInfo>)> callback);
	void fetchGroupMembers(
		int64_t groupId,
		std::function<void(ApiResult<std::vector<GroupMemberEntry>>)> callback);

	void fetchTextSearch(
		const QString &input,
		int page,
		int pageSize,
		std::function<void(ApiResult<PagedTextSearch>)> callback);

	Client(const Client &) = delete;
	Client &operator=(const Client &) = delete;

private:
	struct CacheEntry {
		QByteArray body;
		int httpStatus = 0;
		qint64 expiresAtMs = 0;
	};

	using RawCallback = std::function<void(const QByteArray &, int, const QString &)>;

	Client();
	~Client() override;

	void requestJson(
		const QString &pathAndQuery,
		bool allowCache,
		RawCallback callback);
	void requestWithCredentials(
		const QString &pathAndQuery,
		const QString &apiKey,
		const QString &baseUrl,
		bool allowCache,
		const QString &cacheKey,
		RawCallback callback);

	template <typename T, typename Parser>
	void requestTyped(
			const QString &pathAndQuery,
			bool allowCache,
			Parser parser,
			std::function<void(ApiResult<T>)> callback);

	std::unique_ptr<QNetworkAccessManager> _nam;
	std::map<QString, CacheEntry> _cache;
	std::map<QString, std::vector<RawCallback>> _inFlight;
	rpl::variable<std::optional<double>> _lastBalance;
	rpl::lifetime _lifetime;

};

} // namespace Luxury::FunStat
