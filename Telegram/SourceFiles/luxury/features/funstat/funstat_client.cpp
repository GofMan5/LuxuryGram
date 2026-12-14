/*
This file is part of LuxuryGram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#include "luxury/features/funstat/funstat_client.h"

#include "core/core_settings.h"
#include "luxury/features/funstat/funstat_parser.h"
#include "luxury/libs/json.hpp"
#include "luxury/luxury_settings.h"

#include <QtCore/QCryptographicHash>
#include <QtCore/QDateTime>
#include <QtCore/QDir>
#include <QtCore/QFile>
#include <QtCore/QFileInfo>
#include <QtCore/QPointer>
#include <QtCore/QSaveFile>
#include <QtCore/QUrl>
#include <QtCore/QUrlQuery>
#include <QtNetwork/QNetworkAccessManager>
#include <QtNetwork/QNetworkReply>
#include <QtNetwork/QNetworkRequest>

#include <algorithm>

namespace Luxury::FunStat {
namespace {

using json = nlohmann::json;

constexpr auto kRequestTimeoutMs = 45000;
constexpr auto kFreeCacheTtlMs = qint64(60 * 60 * 1000);
constexpr auto kPaidCacheTtlMs = qint64(7LL * 24 * 60 * 60 * 1000);
constexpr auto kMaxCacheEntries = 512;
constexpr auto kMaxPersistedBodyBytes = 8 * 1024 * 1024;
constexpr auto kSaveDelayMs = crl::time(400);
constexpr auto kCacheSchemaVersion = 1;
constexpr int64_t kKeyProbeUserId = 8104838448LL;

[[nodiscard]] qint64 NowMs() {
	return QDateTime::currentMSecsSinceEpoch();
}

[[nodiscard]] bool IsCacheableSuccessBody(const QByteArray &body) {
	if (body.isEmpty()) {
		return false;
	}
	try {
		const auto doc = json::parse(body.constData(), body.constData() + body.size());
		if (doc.is_object() && doc.contains("success") && doc["success"].is_boolean()) {
			return doc["success"].get<bool>();
		}
		return true;
	} catch (...) {
		return false;
	}
}

[[nodiscard]] QString CacheFilePath() {
	const auto dir = cWorkingDir();
	if (dir.isEmpty()) {
		return QString();
	}
	return dir + u"tdata/luxury_funstat_cache.json"_q;
}

[[nodiscard]] QString KeyFingerprint(const QString &apiKey) {
	const auto trimmed = apiKey.trimmed();
	if (trimmed.isEmpty()) {
		return QString();
	}
	return QString::fromLatin1(
		QCryptographicHash::hash(
			trimmed.toUtf8(),
			QCryptographicHash::Sha256).toHex().left(16));
}

[[nodiscard]] QString StatsMinPath(int64_t userId) {
	return u"/api/v1/users/%1/stats_min"_q.arg(userId);
}

[[nodiscard]] QString ReputationPath(int64_t userId) {
	return u"/api/v1/users/reputation?id=%1"_q.arg(userId);
}

[[nodiscard]] QString GroupsCountPath(int64_t userId) {
	return u"/api/v1/users/%1/groups_count"_q.arg(userId);
}

[[nodiscard]] QString StatsFullPath(int64_t userId) {
	return u"/api/v1/users/%1/stats"_q.arg(userId);
}

[[nodiscard]] QString NamesPath(int64_t userId) {
	return u"/api/v1/users/%1/names"_q.arg(userId);
}

[[nodiscard]] QString UsernamesPath(int64_t userId) {
	return u"/api/v1/users/%1/usernames"_q.arg(userId);
}

[[nodiscard]] QString GroupsPath(int64_t userId) {
	return u"/api/v1/users/%1/groups"_q.arg(userId);
}

[[nodiscard]] QString MessagesPath(
		int64_t userId,
		std::optional<int64_t> groupId,
		const QString &textContains,
		int page,
		int pageSize) {
	auto query = QUrlQuery();
	if (groupId && *groupId != 0) {
		query.addQueryItem(u"group_id"_q, QString::number(*groupId));
	}
	if (!textContains.trimmed().isEmpty()) {
		query.addQueryItem(u"text_contains"_q, textContains.trimmed());
	}
	query.addQueryItem(u"page"_q, QString::number(std::max(page, 1)));
	query.addQueryItem(u"pageSize"_q, QString::number(std::clamp(pageSize, 1, 100)));
	return u"/api/v1/users/%1/messages?"_q.arg(userId)
		+ query.toString(QUrl::FullyEncoded);
}

[[nodiscard]] QString GiftsPath(int64_t userId, int page, int pageSize) {
	auto query = QUrlQuery();
	query.addQueryItem(u"page"_q, QString::number(std::max(page, 1)));
	query.addQueryItem(u"pageSize"_q, QString::number(std::clamp(pageSize, 1, 100)));
	return u"/api/v1/users/%1/gifts_relation?"_q.arg(userId)
		+ query.toString(QUrl::FullyEncoded);
}

[[nodiscard]] QString StickersPath(int64_t userId) {
	return u"/api/v1/users/%1/stickers"_q.arg(userId);
}

[[nodiscard]] QString CommonGroupsPath(int64_t userId) {
	return u"/api/v1/users/%1/common_groups_stat"_q.arg(userId);
}

[[nodiscard]] QString UsernameUsagePath(const QString &username) {
	auto clean = username.trimmed();
	if (clean.startsWith(QChar('@'))) {
		clean.remove(0, 1);
	}
	auto query = QUrlQuery();
	query.addQueryItem(u"username"_q, clean);
	return u"/api/v1/users/username_usage?"_q
		+ query.toString(QUrl::FullyEncoded);
}

[[nodiscard]] QString GroupInfoPath(int64_t groupId) {
	return u"/api/v1/groups/%1"_q.arg(groupId);
}

[[nodiscard]] QString GroupMembersPath(int64_t groupId) {
	return u"/api/v1/groups/%1/members"_q.arg(groupId);
}

[[nodiscard]] QString TextSearchPath(
		const QString &input,
		int page,
		int pageSize) {
	auto query = QUrlQuery();
	query.addQueryItem(u"input"_q, input.trimmed());
	query.addQueryItem(u"page"_q, QString::number(std::max(page, 1)));
	query.addQueryItem(u"pageSize"_q, QString::number(std::clamp(pageSize, 1, 100)));
	return u"/api/v1/text/search?"_q + query.toString(QUrl::FullyEncoded);
}

} // namespace

Client::Client()
: _saveTimer([=] { writeDiskCacheNow(); }) {
	loadDiskCache();

	auto &settings = LuxurySettings::getInstance();
	settings.funStatApiKeyChanges(
	) | rpl::on_next([=](const QString &newKey) {
		const auto newFp = KeyFingerprint(newKey);
		if (newFp != _storedKeyFingerprint) {
			_storedKeyFingerprint = newFp;
			_cache.clear();
			_balance = BalanceSnapshot{};
			updateCacheStatsAndNotify();
			scheduleDiskSave();
		}
	}, _lifetime);

	settings.funStatBaseUrlValue(
	) | rpl::skip(1) | rpl::on_next([=](const QString &) {
		clearCache();
	}, _lifetime);
}

Client::~Client() {
	if (_saveTimer.isActive()) {
		_saveTimer.cancel();
		writeDiskCacheNow();
	}
}

Client &Client::Instance() {
	static Client instance;
	return instance;
}

std::optional<double> Client::lastBalance() const {
	return _balance.current().amount;
}

rpl::producer<std::optional<double>> Client::lastBalanceValue() const {
	return _balance.value(
	) | rpl::map([](const BalanceSnapshot &snap) {
		return snap.amount;
	});
}

BalanceSnapshot Client::balanceSnapshot() const {
	return _balance.current();
}

rpl::producer<BalanceSnapshot> Client::balanceSnapshotValue() const {
	return _balance.value();
}

CacheStats Client::cacheStats() const {
	return _cacheStats.current();
}

rpl::producer<CacheStats> Client::cacheStatsValue() const {
	return _cacheStats.value();
}

rpl::producer<> Client::cacheChanges() const {
	return _cacheChanges.events();
}

QString Client::currentBaseUrl() const {
	return QString::fromStdString(
		NormalizeBaseUrl(LuxurySettings::getInstance().funStatBaseUrl().toStdString()));
}

const Client::CacheEntry *Client::findValidCache(const QString &pathAndQuery) const {
	const auto key = currentBaseUrl() + pathAndQuery;
	const auto it = _cache.find(key);
	if (it == _cache.end() || it->second.expiresAtMs <= NowMs()) {
		return nullptr;
	}
	return &it->second;
}

void Client::updateCacheStatsAndNotify() {
	CacheStats stats;
	const auto now = NowMs();
	for (const auto &[_, entry] : _cache) {
		if (entry.expiresAtMs > now) {
			++stats.entryCount;
			stats.totalBytes += entry.body.size();
		}
	}
	_cacheStats = stats;
	_cacheChanges.fire({});
}

void Client::updateBalanceFromMeta(const ApiMeta &meta, qint64 timestampMs) {
	if (!meta.currentBalance) {
		return;
	}
	auto snap = _balance.current();
	snap.amount = meta.currentBalance;
	if (meta.requestCost) {
		snap.lastCost = meta.requestCost;
	}
	snap.updatedAtMs = timestampMs > 0 ? timestampMs : NowMs();
	snap.syncing = false;
	_balance = snap;
	_storedKeyFingerprint = KeyFingerprint(
		LuxurySettings::getInstance().funStatApiKey());
	scheduleDiskSave();
}

void Client::clearCache() {
	_cache.clear();
	updateCacheStatsAndNotify();
	scheduleDiskSave();
}

void Client::loadDiskCache() {
	const auto path = CacheFilePath();
	if (path.isEmpty()) {
		return;
	}
	QFile file(path);
	if (!file.open(QIODevice::ReadOnly)) {
		return;
	}
	const auto raw = file.readAll();
	if (raw.isEmpty()) {
		return;
	}
	json root;
	try {
		root = json::parse(raw.constData(), raw.constData() + raw.size());
	} catch (...) {
		return;
	}
	if (!root.is_object()) {
		return;
	}
	const auto version = root.contains("version") && root["version"].is_number_integer()
		? root["version"].get<int>()
		: 0;
	if (version != kCacheSchemaVersion) {
		return;
	}
	const auto storedFp = root.contains("keyFingerprint") && root["keyFingerprint"].is_string()
		? QString::fromStdString(root["keyFingerprint"].get<std::string>())
		: QString();
	const auto activeFp = KeyFingerprint(
		LuxurySettings::getInstance().funStatApiKey());
	if (!storedFp.isEmpty() && storedFp != activeFp) {
		return;
	}
	_storedKeyFingerprint = activeFp;

	if (root.contains("balance") && root["balance"].is_object()) {
		const auto &b = root["balance"];
		BalanceSnapshot snap;
		if (b.contains("amount") && b["amount"].is_number()) {
			snap.amount = b["amount"].get<double>();
		}
		if (b.contains("lastCost") && b["lastCost"].is_number()) {
			snap.lastCost = b["lastCost"].get<double>();
		}
		if (b.contains("updatedAtMs") && b["updatedAtMs"].is_number_integer()) {
			snap.updatedAtMs = b["updatedAtMs"].get<qint64>();
		}
		_balance = snap;
	}

	const auto now = NowMs();
	if (root.contains("entries") && root["entries"].is_object()) {
		for (const auto &[k, v] : root["entries"].items()) {
			if (!v.is_object()) {
				continue;
			}
			const auto expiresAtMs = (v.contains("expiresAtMs") && v["expiresAtMs"].is_number_integer())
				? v["expiresAtMs"].get<qint64>()
				: qint64(0);
			if (expiresAtMs <= now) {
				continue;
			}
			const auto bodyStr = (v.contains("body") && v["body"].is_string())
				? v["body"].get<std::string>()
				: std::string();
			if (bodyStr.empty() || int(bodyStr.size()) > kMaxPersistedBodyBytes) {
				continue;
			}
			CacheEntry entry;
			entry.body = QByteArray(bodyStr.data(), int(bodyStr.size()));
			entry.httpStatus = (v.contains("httpStatus") && v["httpStatus"].is_number_integer())
				? v["httpStatus"].get<int>()
				: 200;
			entry.fetchedAtMs = (v.contains("fetchedAtMs") && v["fetchedAtMs"].is_number_integer())
				? v["fetchedAtMs"].get<qint64>()
				: now;
			entry.expiresAtMs = expiresAtMs;
			_cache.emplace(QString::fromStdString(k), std::move(entry));
		}
	}
	updateCacheStatsAndNotify();
}

void Client::scheduleDiskSave() {
	if (!CacheFilePath().isEmpty()) {
		_saveTimer.callOnce(kSaveDelayMs);
	}
}

void Client::writeDiskCacheNow() {
	const auto path = CacheFilePath();
	if (path.isEmpty()) {
		return;
	}
	const auto dir = QFileInfo(path).absolutePath();
	if (!QDir().mkpath(dir)) {
		return;
	}

	json root = json::object();
	root["version"] = kCacheSchemaVersion;
	if (!_storedKeyFingerprint.isEmpty()) {
		root["keyFingerprint"] = _storedKeyFingerprint.toStdString();
	} else {
		const auto fp = KeyFingerprint(LuxurySettings::getInstance().funStatApiKey());
		if (!fp.isEmpty()) {
			root["keyFingerprint"] = fp.toStdString();
		}
	}
	const auto snap = _balance.current();
	if (snap.amount) {
		json bal = json::object();
		bal["amount"] = *snap.amount;
		if (snap.lastCost) {
			bal["lastCost"] = *snap.lastCost;
		}
		bal["updatedAtMs"] = snap.updatedAtMs;
		root["balance"] = std::move(bal);
	}

	json entries = json::object();
	const auto now = NowMs();
	for (const auto &[key, entry] : _cache) {
		if (entry.expiresAtMs <= now || entry.body.size() > kMaxPersistedBodyBytes) {
			continue;
		}
		json item = json::object();
		item["body"] = std::string(entry.body.constData(), size_t(entry.body.size()));
		item["httpStatus"] = entry.httpStatus;
		item["fetchedAtMs"] = entry.fetchedAtMs;
		item["expiresAtMs"] = entry.expiresAtMs;
		entries[key.toStdString()] = std::move(item);
	}
	root["entries"] = std::move(entries);

	const auto bytes = QByteArray::fromStdString(root.dump());
	QSaveFile file(path);
	if (file.open(QIODevice::WriteOnly) && file.write(bytes) == bytes.size()) {
		file.commit();
	}
}

void Client::refreshBalance(std::function<void(bool ok)> callback) {
	const auto &settings = LuxurySettings::getInstance();
	const auto key = settings.funStatApiKey().trimmed();
	const auto baseUrl = currentBaseUrl();
	if (key.isEmpty()) {
		if (callback) {
			callback(false);
		}
		return;
	}
	if (callback) {
		_balanceCallbacks.push_back(std::move(callback));
	}
	auto snap = _balance.current();
	if (snap.syncing) {
		return;
	}
	snap.syncing = true;
	_balance = snap;

	const auto path = StatsMinPath(kKeyProbeUserId);
	const auto weak = QPointer<Client>(this);
	requestWithCredentials(
		path,
		key,
		baseUrl,
		0,
		true,
		u"__balance__"_q + baseUrl + path,
		[weak](
				const QByteArray &body,
				int httpStatus,
				const QString &netError,
				qint64 fetchedAtMs,
				bool) {
			if (!weak) {
				return;
			}
			const auto parsed = ParseUserStatsMin(
				std::string_view(body.constData(), size_t(body.size())),
				httpStatus ? httpStatus : 200);
			const auto ok = netError.isEmpty() && parsed.ok;
			if (parsed.meta.currentBalance) {
				weak->updateBalanceFromMeta(parsed.meta, fetchedAtMs);
			} else {
				auto cur = weak->_balance.current();
				cur.syncing = false;
				weak->_balance = cur;
			}
			auto cbs = std::move(weak->_balanceCallbacks);
			weak->_balanceCallbacks.clear();
			for (const auto &cb : cbs) {
				cb(ok);
			}
		});
}

void Client::requestJson(
		const QString &pathAndQuery,
		qint64 cacheTtlMs,
		bool forceRefresh,
		RawCallback callback) {
	const auto &settings = LuxurySettings::getInstance();
	const auto apiKey = settings.funStatApiKey().trimmed();
	const auto baseUrl = currentBaseUrl();
	if (apiKey.isEmpty()) {
		callback(QByteArray(), 401, u"FunStat API key is not configured"_q, 0, false);
		return;
	}
	const auto cacheKey = baseUrl + pathAndQuery;
	requestWithCredentials(
		pathAndQuery,
		apiKey,
		baseUrl,
		cacheTtlMs,
		forceRefresh,
		cacheKey,
		std::move(callback));
}

void Client::requestWithCredentials(
		const QString &pathAndQuery,
		const QString &apiKey,
		const QString &baseUrl,
		qint64 cacheTtlMs,
		bool forceRefresh,
		const QString &cacheKey,
		RawCallback callback) {
	if (!forceRefresh && cacheTtlMs > 0) {
		const auto it = _cache.find(cacheKey);
		if (it != _cache.end() && it->second.expiresAtMs > NowMs()) {
			callback(
				it->second.body,
				it->second.httpStatus,
				QString(),
				it->second.fetchedAtMs,
				true);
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
		callback(QByteArray(), 0, u"Invalid FunStat server URL"_q, 0, false);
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
		const auto now = NowMs();
		const auto httpStatus = reply->attribute(
			QNetworkRequest::HttpStatusCodeAttribute).toInt();
		const auto body = reply->readAll();
		const auto netError = (reply->error() != QNetworkReply::NoError && httpStatus == 0)
			? reply->errorString()
			: QString();

		if (cacheTtlMs > 0
			&& httpStatus >= 200
			&& httpStatus < 300
			&& netError.isEmpty()
			&& IsCacheableSuccessBody(body)) {
			if (weak->_cache.size() >= kMaxCacheEntries
				&& !weak->_cache.contains(cacheKey)) {
				auto oldest = weak->_cache.begin();
				for (auto it = weak->_cache.begin(); it != weak->_cache.end(); ++it) {
					if (it->second.fetchedAtMs < oldest->second.fetchedAtMs) {
						oldest = it;
					}
				}
				if (oldest != weak->_cache.end()) {
					weak->_cache.erase(oldest);
				}
			}
			weak->_cache[cacheKey] = CacheEntry{
				.body = body,
				.httpStatus = httpStatus,
				.fetchedAtMs = now,
				.expiresAtMs = now + cacheTtlMs,
			};
			weak->updateCacheStatsAndNotify();
			weak->scheduleDiskSave();
		}

		auto callbacks = std::vector<RawCallback>();
		if (const auto it = weak->_inFlight.find(cacheKey); it != weak->_inFlight.end()) {
			callbacks = std::move(it->second);
			weak->_inFlight.erase(it);
		}
		for (const auto &cb : callbacks) {
			cb(body, httpStatus, netError, now, false);
		}
	});
}

template <typename T, typename Parser>
std::optional<ApiResult<T>> Client::peekTyped(
		const QString &pathAndQuery,
		Parser parser) const {
	const auto *entry = findValidCache(pathAndQuery);
	if (!entry) {
		return std::nullopt;
	}
	auto parsed = parser(
		std::string_view(entry->body.constData(), size_t(entry->body.size())),
		entry->httpStatus ? entry->httpStatus : 200);
	if (!parsed.ok) {
		return std::nullopt;
	}
	parsed.meta.fromCache = true;
	parsed.meta.fetchedAtMs = int64_t(entry->fetchedAtMs);
	return parsed;
}

template <typename T, typename Parser>
void Client::requestTyped(
		const QString &pathAndQuery,
		qint64 cacheTtlMs,
		bool forceRefresh,
		Parser parser,
		std::function<void(ApiResult<T>)> callback) {
	const auto weak = QPointer<Client>(this);
	requestJson(pathAndQuery, cacheTtlMs, forceRefresh, [
		weak,
		parser,
		callback = std::move(callback)
	](
			const QByteArray &body,
			int httpStatus,
			const QString &netError,
			qint64 fetchedAtMs,
			bool fromCache) {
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
		parsed.meta.fromCache = fromCache;
		parsed.meta.fetchedAtMs = int64_t(fetchedAtMs);
		if (weak && !fromCache && parsed.meta.currentBalance) {
			weak->updateBalanceFromMeta(parsed.meta, fetchedAtMs);
		}
		callback(std::move(parsed));
	});
}

std::optional<ApiResult<UserStatsMin>> Client::peekUserStatsMin(int64_t userId) const {
	return peekTyped<UserStatsMin>(StatsMinPath(userId), &ParseUserStatsMin);
}

std::optional<ApiResult<UserReputation>> Client::peekUserReputation(int64_t userId) const {
	return peekTyped<UserReputation>(ReputationPath(userId), &ParseUserReputation);
}

std::optional<ApiResult<UserStatsFull>> Client::peekUserStatsFull(int64_t userId) const {
	return peekTyped<UserStatsFull>(StatsFullPath(userId), &ParseUserStatsFull);
}

std::optional<ApiResult<std::vector<HistoryEntry>>> Client::peekUserNames(int64_t userId) const {
	return peekTyped<std::vector<HistoryEntry>>(NamesPath(userId), &ParseHistoryEntries);
}

std::optional<ApiResult<std::vector<HistoryEntry>>> Client::peekUserUsernames(int64_t userId) const {
	return peekTyped<std::vector<HistoryEntry>>(UsernamesPath(userId), &ParseHistoryEntries);
}

std::optional<ApiResult<std::vector<UserGroupEntry>>> Client::peekUserGroups(int64_t userId) const {
	return peekTyped<std::vector<UserGroupEntry>>(GroupsPath(userId), &ParseUserGroups);
}

std::optional<ApiResult<PagedMessages>> Client::peekUserMessages(
		int64_t userId,
		std::optional<int64_t> groupId,
		const QString &textContains,
		int page,
		int pageSize) const {
	return peekTyped<PagedMessages>(
		MessagesPath(userId, groupId, textContains, page, pageSize),
		&ParsePagedMessages);
}

std::optional<ApiResult<std::vector<GiftRelationEntry>>> Client::peekUserGiftsRelation(
		int64_t userId,
		int page,
		int pageSize) const {
	return peekTyped<std::vector<GiftRelationEntry>>(
		GiftsPath(userId, page, pageSize),
		&ParseGiftRelations);
}

std::optional<ApiResult<std::vector<StickerPackEntry>>> Client::peekUserStickers(int64_t userId) const {
	return peekTyped<std::vector<StickerPackEntry>>(StickersPath(userId), &ParseStickerPacks);
}

std::optional<ApiResult<std::vector<CommonGroupStatEntry>>> Client::peekUserCommonGroupsStat(int64_t userId) const {
	return peekTyped<std::vector<CommonGroupStatEntry>>(CommonGroupsPath(userId), &ParseCommonGroupsStat);
}

std::optional<ApiResult<UsernameUsageInfo>> Client::peekUsernameUsage(const QString &username) const {
	return peekTyped<UsernameUsageInfo>(UsernameUsagePath(username), &ParseUsernameUsage);
}

std::optional<ApiResult<GroupInfo>> Client::peekGroupInfo(int64_t groupId) const {
	return peekTyped<GroupInfo>(GroupInfoPath(groupId), &ParseGroupInfo);
}

std::optional<ApiResult<std::vector<GroupMemberEntry>>> Client::peekGroupMembers(int64_t groupId) const {
	return peekTyped<std::vector<GroupMemberEntry>>(GroupMembersPath(groupId), &ParseGroupMembers);
}

void Client::fetchUserStatsMin(
		int64_t userId,
		std::function<void(ApiResult<UserStatsMin>)> callback,
		bool forceRefresh) {
	requestTyped<UserStatsMin>(
		StatsMinPath(userId),
		kFreeCacheTtlMs,
		forceRefresh,
		&ParseUserStatsMin,
		std::move(callback));
}

void Client::fetchUserReputation(
		int64_t userId,
		std::function<void(ApiResult<UserReputation>)> callback,
		bool forceRefresh) {
	requestTyped<UserReputation>(
		ReputationPath(userId),
		kFreeCacheTtlMs,
		forceRefresh,
		&ParseUserReputation,
		std::move(callback));
}

void Client::fetchUserGroupsCount(
		int64_t userId,
		std::function<void(ApiResult<int64_t>)> callback,
		bool forceRefresh) {
	requestTyped<int64_t>(
		GroupsCountPath(userId),
		kFreeCacheTtlMs,
		forceRefresh,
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
	const auto path = StatsMinPath(kKeyProbeUserId);
	const auto weak = QPointer<Client>(this);
	requestWithCredentials(
		path,
		trimmedKey,
		normalizedBase,
		0,
		true,
		u"__probe__"_q + normalizedBase + path,
		[weak, callback = std::move(callback)](
				const QByteArray &body,
				int httpStatus,
				const QString &netError,
				qint64 fetchedAtMs,
				bool) {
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
			parsed.meta.fetchedAtMs = int64_t(fetchedAtMs);
			if (weak && parsed.meta.currentBalance) {
				weak->updateBalanceFromMeta(parsed.meta, fetchedAtMs);
			}
			callback(std::move(parsed));
		});
}

void Client::fetchUserStatsFull(
		int64_t userId,
		std::function<void(ApiResult<UserStatsFull>)> callback,
		bool forceRefresh) {
	requestTyped<UserStatsFull>(
		StatsFullPath(userId),
		kPaidCacheTtlMs,
		forceRefresh,
		&ParseUserStatsFull,
		std::move(callback));
}

void Client::fetchUserNames(
		int64_t userId,
		std::function<void(ApiResult<std::vector<HistoryEntry>>)> callback,
		bool forceRefresh) {
	requestTyped<std::vector<HistoryEntry>>(
		NamesPath(userId),
		kPaidCacheTtlMs,
		forceRefresh,
		&ParseHistoryEntries,
		std::move(callback));
}

void Client::fetchUserUsernames(
		int64_t userId,
		std::function<void(ApiResult<std::vector<HistoryEntry>>)> callback,
		bool forceRefresh) {
	requestTyped<std::vector<HistoryEntry>>(
		UsernamesPath(userId),
		kPaidCacheTtlMs,
		forceRefresh,
		&ParseHistoryEntries,
		std::move(callback));
}

void Client::fetchUserGroups(
		int64_t userId,
		std::function<void(ApiResult<std::vector<UserGroupEntry>>)> callback,
		bool forceRefresh) {
	requestTyped<std::vector<UserGroupEntry>>(
		GroupsPath(userId),
		kPaidCacheTtlMs,
		forceRefresh,
		&ParseUserGroups,
		std::move(callback));
}

void Client::fetchUserMessages(
		int64_t userId,
		std::optional<int64_t> groupId,
		const QString &textContains,
		int page,
		int pageSize,
		std::function<void(ApiResult<PagedMessages>)> callback,
		bool forceRefresh) {
	requestTyped<PagedMessages>(
		MessagesPath(userId, groupId, textContains, page, pageSize),
		kPaidCacheTtlMs,
		forceRefresh,
		&ParsePagedMessages,
		std::move(callback));
}

void Client::fetchUserGiftsRelation(
		int64_t userId,
		int page,
		int pageSize,
		std::function<void(ApiResult<std::vector<GiftRelationEntry>>)> callback,
		bool forceRefresh) {
	requestTyped<std::vector<GiftRelationEntry>>(
		GiftsPath(userId, page, pageSize),
		kPaidCacheTtlMs,
		forceRefresh,
		&ParseGiftRelations,
		std::move(callback));
}

void Client::fetchUserStickers(
		int64_t userId,
		std::function<void(ApiResult<std::vector<StickerPackEntry>>)> callback,
		bool forceRefresh) {
	requestTyped<std::vector<StickerPackEntry>>(
		StickersPath(userId),
		kPaidCacheTtlMs,
		forceRefresh,
		&ParseStickerPacks,
		std::move(callback));
}

void Client::fetchUserCommonGroupsStat(
		int64_t userId,
		std::function<void(ApiResult<std::vector<CommonGroupStatEntry>>)> callback,
		bool forceRefresh) {
	requestTyped<std::vector<CommonGroupStatEntry>>(
		CommonGroupsPath(userId),
		kPaidCacheTtlMs,
		forceRefresh,
		&ParseCommonGroupsStat,
		std::move(callback));
}

void Client::fetchUsernameUsage(
		const QString &username,
		std::function<void(ApiResult<UsernameUsageInfo>)> callback,
		bool forceRefresh) {
	requestTyped<UsernameUsageInfo>(
		UsernameUsagePath(username),
		kPaidCacheTtlMs,
		forceRefresh,
		&ParseUsernameUsage,
		std::move(callback));
}

void Client::fetchGroupInfo(
		int64_t groupId,
		std::function<void(ApiResult<GroupInfo>)> callback,
		bool forceRefresh) {
	requestTyped<GroupInfo>(
		GroupInfoPath(groupId),
		kPaidCacheTtlMs,
		forceRefresh,
		&ParseGroupInfo,
		std::move(callback));
}

void Client::fetchGroupMembers(
		int64_t groupId,
		std::function<void(ApiResult<std::vector<GroupMemberEntry>>)> callback,
		bool forceRefresh) {
	requestTyped<std::vector<GroupMemberEntry>>(
		GroupMembersPath(groupId),
		kPaidCacheTtlMs,
		forceRefresh,
		&ParseGroupMembers,
		std::move(callback));
}

void Client::fetchTextSearch(
		const QString &input,
		int page,
		int pageSize,
		std::function<void(ApiResult<PagedTextSearch>)> callback,
		bool forceRefresh) {
	requestTyped<PagedTextSearch>(
		TextSearchPath(input, page, pageSize),
		kPaidCacheTtlMs,
		forceRefresh,
		&ParsePagedTextSearch,
		std::move(callback));
}

} // namespace Luxury::FunStat
