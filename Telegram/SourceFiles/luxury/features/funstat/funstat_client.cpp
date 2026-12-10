/*
This file is part of LuxuryGram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#include "luxury/features/funstat/funstat_client.h"

#include "luxury/features/funstat/funstat_parser.h"
#include "luxury/luxury_settings.h"

#include <QtCore/QDateTime>
#include <QtCore/QPointer>
#include <QtCore/QUrl>
#include <QtCore/QUrlQuery>
#include <QtNetwork/QNetworkAccessManager>
#include <QtNetwork/QNetworkReply>
#include <QtNetwork/QNetworkRequest>

#include <algorithm>

namespace Luxury::FunStat {
namespace {

constexpr auto kRequestTimeoutMs = 15000;
constexpr auto kCacheTtlMs = qint64(5 * 60 * 1000);
constexpr auto kMaxCacheEntries = 256;
constexpr int64_t kKeyProbeUserId = 8104838448LL;

[[nodiscard]] qint64 NowMs() {
	return QDateTime::currentMSecsSinceEpoch();
}

} // namespace

Client::Client() {
	auto &settings = LuxurySettings::getInstance();
	settings.funStatApiKeyChanges(
	) | rpl::on_next([=](const QString &) {
		clearCache();
		_lastBalance = std::nullopt;
	}, _lifetime);

	settings.funStatBaseUrlValue(
	) | rpl::skip(1) | rpl::on_next([=](const QString &) {
		clearCache();
	}, _lifetime);
}

Client::~Client() = default;

Client &Client::Instance() {
	static Client instance;
	return instance;
}

std::optional<double> Client::lastBalance() const {
	return _lastBalance.current();
}

rpl::producer<std::optional<double>> Client::lastBalanceValue() const {
	return _lastBalance.value();
}

void Client::clearCache() {
	_cache.clear();
}

void Client::requestJson(
		const QString &pathAndQuery,
		bool allowCache,
		RawCallback callback) {
	const auto &settings = LuxurySettings::getInstance();
	const auto apiKey = settings.funStatApiKey().trimmed();
	const auto baseUrl = QString::fromStdString(
		NormalizeBaseUrl(settings.funStatBaseUrl().toStdString()));
	if (apiKey.isEmpty()) {
		callback(QByteArray(), 401, u"FunStat API key is not configured"_q);
		return;
	}
	const auto cacheKey = baseUrl + pathAndQuery;
	requestWithCredentials(
		pathAndQuery,
		apiKey,
		baseUrl,
		allowCache,
		cacheKey,
		std::move(callback));
}

void Client::requestWithCredentials(
		const QString &pathAndQuery,
		const QString &apiKey,
		const QString &baseUrl,
		bool allowCache,
		const QString &cacheKey,
		RawCallback callback) {
	if (allowCache) {
		const auto it = _cache.find(cacheKey);
		if (it != _cache.end() && it->second.expiresAtMs > NowMs()) {
			callback(it->second.body, it->second.httpStatus, QString());
			return;
		}
	}
	if (const auto it = _inFlight.find(cacheKey); it != _inFlight.end()) {
		it->second.push_back(std::move(callback));
		return;
	}

	if (!_nam) {
		_nam = std::make_unique<QNetworkAccessManager>();
	}

	const auto url = QUrl(baseUrl + pathAndQuery);
	if (!url.isValid() || (url.scheme() != u"http"_q && url.scheme() != u"https"_q)) {
		callback(QByteArray(), 0, u"Invalid FunStat server URL"_q);
		return;
	}

	_inFlight[cacheKey].push_back(std::move(callback));

	QNetworkRequest req(url);
	req.setRawHeader("Accept", "application/json");
	req.setRawHeader("Authorization", "Bearer " + apiKey.toUtf8());
	req.setTransferTimeout(kRequestTimeoutMs);

	auto *reply = _nam->get(req);
	const auto weak = QPointer<Client>(this);
	connect(reply, &QNetworkReply::finished, this, [=] {
		reply->deleteLater();
		if (!weak) {
			return;
		}
		const auto httpStatus = reply->attribute(
			QNetworkRequest::HttpStatusCodeAttribute).toInt();
		const auto body = reply->readAll();
		const auto netError = (reply->error() != QNetworkReply::NoError && httpStatus == 0)
			? reply->errorString()
			: QString();

		if (allowCache && httpStatus >= 200 && httpStatus < 300 && netError.isEmpty()) {
			if (weak->_cache.size() >= kMaxCacheEntries) {
				weak->_cache.clear();
			}
			weak->_cache[cacheKey] = CacheEntry{
				.body = body,
				.httpStatus = httpStatus,
				.expiresAtMs = NowMs() + kCacheTtlMs,
			};
		}

		auto callbacks = std::vector<RawCallback>();
		if (const auto it = weak->_inFlight.find(cacheKey); it != weak->_inFlight.end()) {
			callbacks = std::move(it->second);
			weak->_inFlight.erase(it);
		}
		for (const auto &cb : callbacks) {
			cb(body, httpStatus, netError);
		}
	});
}

template <typename T, typename Parser>
void Client::requestTyped(
		const QString &pathAndQuery,
		bool allowCache,
		Parser parser,
		std::function<void(ApiResult<T>)> callback) {
	const auto weak = QPointer<Client>(this);
	requestJson(pathAndQuery, allowCache, [
		weak,
		parser,
		callback = std::move(callback)
	](const QByteArray &body, int httpStatus, const QString &netError) {
		if (!netError.isEmpty() && body.isEmpty()) {
			ApiResult<T> err;
			err.ok = false;
			err.httpStatus = httpStatus;
			err.meta.success = false;
			err.meta.errorMessage = netError.toStdString();
			callback(std::move(err));
			return;
		}
		auto parsed = parser(
			std::string_view(body.constData(), size_t(body.size())),
			httpStatus ? httpStatus : 200);
		if (parsed.meta.errorMessage.empty() && !netError.isEmpty()) {
			parsed.meta.errorMessage = netError.toStdString();
		}
		if (weak && parsed.meta.currentBalance) {
			weak->_lastBalance = parsed.meta.currentBalance;
		}
		callback(std::move(parsed));
	});
}

void Client::fetchUserStatsMin(
		int64_t userId,
		std::function<void(ApiResult<UserStatsMin>)> callback) {
	requestTyped<UserStatsMin>(
		u"/api/v1/users/%1/stats_min"_q.arg(userId),
		true,
		&ParseUserStatsMin,
		std::move(callback));
}

void Client::fetchUserReputation(
		int64_t userId,
		std::function<void(ApiResult<UserReputation>)> callback) {
	requestTyped<UserReputation>(
		u"/api/v1/users/reputation?id=%1"_q.arg(userId),
		true,
		&ParseUserReputation,
		std::move(callback));
}

void Client::fetchUserGroupsCount(
		int64_t userId,
		std::function<void(ApiResult<int64_t>)> callback) {
	requestTyped<int64_t>(
		u"/api/v1/users/%1/groups_count"_q.arg(userId),
		true,
		&ParseIntResult,
		std::move(callback));
}

void Client::testApiKey(
		const QString &apiKey,
		const QString &baseUrl,
		std::function<void(ApiResult<UserStatsMin>)> callback) {
	const auto trimmedKey = apiKey.trimmed();
	const auto normalizedBase = QString::fromStdString(
		NormalizeBaseUrl(baseUrl.toStdString()));
	if (trimmedKey.isEmpty()) {
		ApiResult<UserStatsMin> err;
		err.httpStatus = 401;
		err.meta.errorMessage = "Empty API key";
		callback(std::move(err));
		return;
	}
	const auto path = u"/api/v1/users/%1/stats_min"_q.arg(kKeyProbeUserId);
	const auto weak = QPointer<Client>(this);
	requestWithCredentials(
		path,
		trimmedKey,
		normalizedBase,
		false,
		u"__probe__"_q + normalizedBase + path,
		[weak, callback = std::move(callback)](
				const QByteArray &body,
				int httpStatus,
				const QString &netError) {
			if (!netError.isEmpty() && body.isEmpty()) {
				ApiResult<UserStatsMin> err;
				err.httpStatus = httpStatus;
				err.meta.errorMessage = netError.toStdString();
				callback(std::move(err));
				return;
			}
			auto parsed = ParseUserStatsMin(
				std::string_view(body.constData(), size_t(body.size())),
				httpStatus ? httpStatus : 200);
			if (parsed.meta.errorMessage.empty() && !netError.isEmpty()) {
				parsed.meta.errorMessage = netError.toStdString();
			}
			if (weak && parsed.meta.currentBalance) {
				weak->_lastBalance = parsed.meta.currentBalance;
			}
			callback(std::move(parsed));
		});
}

void Client::fetchUserStatsFull(
		int64_t userId,
		std::function<void(ApiResult<UserStatsFull>)> callback) {
	requestTyped<UserStatsFull>(
		u"/api/v1/users/%1/stats"_q.arg(userId),
		true,
		&ParseUserStatsFull,
		std::move(callback));
}

void Client::fetchUserNames(
		int64_t userId,
		std::function<void(ApiResult<std::vector<HistoryEntry>>)> callback) {
	requestTyped<std::vector<HistoryEntry>>(
		u"/api/v1/users/%1/names"_q.arg(userId),
		true,
		&ParseHistoryEntries,
		std::move(callback));
}

void Client::fetchUserUsernames(
		int64_t userId,
		std::function<void(ApiResult<std::vector<HistoryEntry>>)> callback) {
	requestTyped<std::vector<HistoryEntry>>(
		u"/api/v1/users/%1/usernames"_q.arg(userId),
		true,
		&ParseHistoryEntries,
		std::move(callback));
}

void Client::fetchUserGroups(
		int64_t userId,
		std::function<void(ApiResult<std::vector<UserGroupEntry>>)> callback) {
	requestTyped<std::vector<UserGroupEntry>>(
		u"/api/v1/users/%1/groups"_q.arg(userId),
		true,
		&ParseUserGroups,
		std::move(callback));
}

void Client::fetchUserMessages(
		int64_t userId,
		std::optional<int64_t> groupId,
		const QString &textContains,
		int page,
		int pageSize,
		std::function<void(ApiResult<PagedMessages>)> callback) {
	auto query = QUrlQuery();
	if (groupId && *groupId != 0) {
		query.addQueryItem(u"group_id"_q, QString::number(*groupId));
	}
	if (!textContains.trimmed().isEmpty()) {
		query.addQueryItem(u"text_contains"_q, textContains.trimmed());
	}
	query.addQueryItem(u"page"_q, QString::number(std::max(page, 1)));
	query.addQueryItem(u"pageSize"_q, QString::number(std::clamp(pageSize, 1, 100)));
	requestTyped<PagedMessages>(
		u"/api/v1/users/%1/messages?"_q.arg(userId) + query.toString(QUrl::FullyEncoded),
		true,
		&ParsePagedMessages,
		std::move(callback));
}

void Client::fetchUserGiftsRelation(
		int64_t userId,
		int page,
		int pageSize,
		std::function<void(ApiResult<std::vector<GiftRelationEntry>>)> callback) {
	auto query = QUrlQuery();
	query.addQueryItem(u"page"_q, QString::number(std::max(page, 1)));
	query.addQueryItem(u"pageSize"_q, QString::number(std::clamp(pageSize, 1, 100)));
	requestTyped<std::vector<GiftRelationEntry>>(
		u"/api/v1/users/%1/gifts_relation?"_q.arg(userId) + query.toString(QUrl::FullyEncoded),
		true,
		&ParseGiftRelations,
		std::move(callback));
}

void Client::fetchUserStickers(
		int64_t userId,
		std::function<void(ApiResult<std::vector<StickerPackEntry>>)> callback) {
	requestTyped<std::vector<StickerPackEntry>>(
		u"/api/v1/users/%1/stickers"_q.arg(userId),
		true,
		&ParseStickerPacks,
		std::move(callback));
}

void Client::fetchUserCommonGroupsStat(
		int64_t userId,
		std::function<void(ApiResult<std::vector<CommonGroupStatEntry>>)> callback) {
	requestTyped<std::vector<CommonGroupStatEntry>>(
		u"/api/v1/users/%1/common_groups_stat"_q.arg(userId),
		true,
		&ParseCommonGroupsStat,
		std::move(callback));
}

void Client::fetchUsernameUsage(
		const QString &username,
		std::function<void(ApiResult<UsernameUsageInfo>)> callback) {
	auto clean = username.trimmed();
	if (clean.startsWith(QChar('@'))) {
		clean.remove(0, 1);
	}
	auto query = QUrlQuery();
	query.addQueryItem(u"username"_q, clean);
	requestTyped<UsernameUsageInfo>(
		u"/api/v1/users/username_usage?"_q + query.toString(QUrl::FullyEncoded),
		true,
		&ParseUsernameUsage,
		std::move(callback));
}

void Client::fetchGroupInfo(
		int64_t groupId,
		std::function<void(ApiResult<GroupInfo>)> callback) {
	requestTyped<GroupInfo>(
		u"/api/v1/groups/%1"_q.arg(groupId),
		true,
		&ParseGroupInfo,
		std::move(callback));
}

void Client::fetchGroupMembers(
		int64_t groupId,
		std::function<void(ApiResult<std::vector<GroupMemberEntry>>)> callback) {
	requestTyped<std::vector<GroupMemberEntry>>(
		u"/api/v1/groups/%1/members"_q.arg(groupId),
		true,
		&ParseGroupMembers,
		std::move(callback));
}

void Client::fetchTextSearch(
		const QString &input,
		int page,
		int pageSize,
		std::function<void(ApiResult<PagedTextSearch>)> callback) {
	auto query = QUrlQuery();
	query.addQueryItem(u"input"_q, input.trimmed());
	query.addQueryItem(u"page"_q, QString::number(std::max(page, 1)));
	query.addQueryItem(u"pageSize"_q, QString::number(std::clamp(pageSize, 1, 100)));
	requestTyped<PagedTextSearch>(
		u"/api/v1/text/search?"_q + query.toString(QUrl::FullyEncoded),
		true,
		&ParsePagedTextSearch,
		std::move(callback));
}

} // namespace Luxury::FunStat
