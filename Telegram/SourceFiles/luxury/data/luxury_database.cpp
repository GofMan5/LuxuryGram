// This is the source code of AyuGram for Desktop.
//
// We do not and cannot prevent the use of our code,
// but be respectful and credit the original author.
//
// Copyright @Radolyn, 2026
#include "luxury/data/luxury_database.h"

#include "luxury/data/entities.h"
#include "luxury/libs/sqlite/sqlite3.h"
#include "base/basic_types.h"
#include "base/debug_log.h"
#include "base/unixtime.h"

#include <crl/crl_queue.h>
#include <gsl/gsl>
#include <lz4.h>

#include <QFile>
#include <QString>

#include <algorithm>
#include <array>
#include <atomic>
#include <cctype>
#include <charconv>
#include <cstdint>
#include <cstring>
#include <limits>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <set>
#include <stdexcept>
#include <string>
#include <string_view>
#include <unordered_map>
#include <utility>
#include <vector>

namespace {

constexpr auto kDatabasePath = "./tdata/ayudata.db";
constexpr int kLatestSchemaVersion = 3;

// Long enough to outlast a WAL checkpoint by another connection, short enough
// that a stuck writer surfaces as a logged failure instead of a frozen UI. Also
// what bounds the drain at quit: a task cannot park on a lock, it fails.
constexpr auto kBusyTimeoutMs = 3000;

constexpr auto kMaxOnlineEventsPerPeer = 200;
constexpr auto kMaxWatchEventsPerPeer = 200;

constexpr auto kFtsBackfillBatchSize = 512;
constexpr auto kPackMinBytes = std::size_t(128);
constexpr auto kPackMinSavingsBytes = std::size_t(16);
constexpr auto kPackHeaderBytes = std::size_t(12);
constexpr auto kMaxPackedUncompressedBytes = std::size_t(16 * 1024 * 1024);
constexpr std::array<char, 4> kPackMagic = { 'L', 'Z', '4', '1' };

// One queue, so posted work runs in the order it was posted. WriteMutex keeps
// direct calls safe too, while read-only WAL connections run without taking
// WriteMutex so reads and UI probes do not block on background writers.
crl::queue DatabaseQueue;

struct StmtDeleter {
	void operator()(sqlite3_stmt *stmt) const noexcept {
		if (stmt) {
			sqlite3_finalize(stmt);
		}
	}
};
using StmtPtr = std::unique_ptr<sqlite3_stmt, StmtDeleter>;

class ScopedReset final {
public:
	explicit ScopedReset(sqlite3_stmt *stmt) : _stmt(stmt) {
	}
	~ScopedReset() {
		if (_stmt) {
			sqlite3_reset(_stmt);
			sqlite3_clear_bindings(_stmt);
		}
	}
	ScopedReset(const ScopedReset &) = delete;
	ScopedReset &operator=(const ScopedReset &) = delete;

private:
	sqlite3_stmt *_stmt = nullptr;
};

[[nodiscard]] std::string QuoteIdentifier(std::string_view name) {
	auto out = std::string();
	out.reserve(name.size() + 2);
	out.push_back('"');
	for (const char ch : name) {
		if (ch == '"') {
			out.push_back('"');
		}
		out.push_back(ch);
	}
	out.push_back('"');
	return out;
}

[[noreturn]] void ThrowSqliteError(sqlite3 *db, const char *context) {
	const auto message = db
		? sqlite3_errmsg(db)
		: "SQLite connection is null";
	throw std::runtime_error(std::string(context) + ": " + message);
}

void ExecSql(sqlite3 *db, const std::string &sql) {
	char *errMsg = nullptr;
	const auto rc = sqlite3_exec(db, sql.c_str(), nullptr, nullptr, &errMsg);
	if (rc != SQLITE_OK) {
		auto message = errMsg ? std::string(errMsg) : std::string(sqlite3_errmsg(db));
		if (errMsg) {
			sqlite3_free(errMsg);
		}
		throw std::runtime_error(message);
	}
}

[[nodiscard]] StmtPtr PrepareStmt(
		sqlite3 *db,
		const char *sql,
		bool persistent = false) {
	sqlite3_stmt *raw = nullptr;
	const auto flags = persistent ? SQLITE_PREPARE_PERSISTENT : 0U;
	const auto rc = sqlite3_prepare_v3(db, sql, -1, flags, &raw, nullptr);
	if (rc != SQLITE_OK) {
		ThrowSqliteError(db, "sqlite3_prepare_v3");
	}
	return StmtPtr(raw);
}

void ConfigureConnection(sqlite3 *db) {
	sqlite3_busy_timeout(db, kBusyTimeoutMs);
	int ignored = 0;
	sqlite3_db_config(db, SQLITE_DBCONFIG_DQS_DML, 0, &ignored);
	sqlite3_db_config(db, SQLITE_DBCONFIG_DQS_DDL, 0, &ignored);
}

class Transaction final {
public:
	explicit Transaction(sqlite3 *db, bool immediate = true) : _db(db) {
		ExecSql(_db, immediate ? "BEGIN IMMEDIATE" : "BEGIN");
	}
	~Transaction() {
		if (!_committed && _db) {
			sqlite3_exec(_db, "ROLLBACK", nullptr, nullptr, nullptr);
		}
	}
	void commit() {
		ExecSql(_db, "COMMIT");
		_committed = true;
	}
	Transaction(const Transaction &) = delete;
	Transaction &operator=(const Transaction &) = delete;

private:
	sqlite3 *_db = nullptr;
	bool _committed = false;
};

void StepExpectDone(sqlite3 *db, sqlite3_stmt *stmt) {
	const auto rc = sqlite3_step(stmt);
	if (rc != SQLITE_DONE) {
		ThrowSqliteError(db, "sqlite3_step");
	}
}

void BindText(
		sqlite3_stmt *stmt,
		int index,
		std::string_view value,
		bool transient = false) {
	const auto bytes = static_cast<int>(value.size());
	sqlite3_bind_text(
		stmt,
		index,
		bytes > 0 ? value.data() : "",
		bytes,
		transient ? SQLITE_TRANSIENT : SQLITE_STATIC);
}

void BindBlob(
		sqlite3_stmt *stmt,
		int index,
		const std::vector<char> &value,
		bool transient = false) {
	const auto bytes = static_cast<int>(value.size());
	sqlite3_bind_blob(
		stmt,
		index,
		bytes > 0 ? static_cast<const void*>(value.data()) : static_cast<const void*>(""),
		bytes,
		transient ? SQLITE_TRANSIENT : SQLITE_STATIC);
}

void BindBlobBytes(
		sqlite3_stmt *stmt,
		int index,
		const std::vector<std::uint8_t> &value,
		bool transient = false) {
	const auto bytes = static_cast<int>(value.size());
	sqlite3_bind_blob(
		stmt,
		index,
		bytes > 0 ? static_cast<const void*>(value.data()) : static_cast<const void*>(""),
		bytes,
		transient ? SQLITE_TRANSIENT : SQLITE_STATIC);
}

[[nodiscard]] std::string ReadText(sqlite3_stmt *stmt, int column) {
	const auto bytes = sqlite3_column_bytes(stmt, column);
	if (bytes <= 0) {
		return {};
	}
	const auto *ptr = reinterpret_cast<const char*>(
		sqlite3_column_text(stmt, column));
	if (!ptr) {
		return {};
	}
	return std::string(ptr, static_cast<std::size_t>(bytes));
}

[[nodiscard]] std::string_view ReadTextView(sqlite3_stmt *stmt, int column) {
	const auto bytes = sqlite3_column_bytes(stmt, column);
	if (bytes <= 0) {
		return {};
	}
	const auto *ptr = reinterpret_cast<const char*>(
		sqlite3_column_text(stmt, column));
	if (!ptr) {
		return {};
	}
	return std::string_view(ptr, static_cast<std::size_t>(bytes));
}

[[nodiscard]] std::vector<char> ReadBlob(sqlite3_stmt *stmt, int column) {
	const auto bytes = sqlite3_column_bytes(stmt, column);
	if (bytes <= 0) {
		return {};
	}
	const auto *ptr = reinterpret_cast<const char*>(
		sqlite3_column_blob(stmt, column));
	if (!ptr) {
		return {};
	}
	return std::vector<char>(ptr, ptr + static_cast<std::size_t>(bytes));
}

void WriteUint32LE(std::uint8_t *dst, std::uint32_t value) {
	dst[0] = static_cast<std::uint8_t>(value & 0xFFU);
	dst[1] = static_cast<std::uint8_t>((value >> 8) & 0xFFU);
	dst[2] = static_cast<std::uint8_t>((value >> 16) & 0xFFU);
	dst[3] = static_cast<std::uint8_t>((value >> 24) & 0xFFU);
}

[[nodiscard]] std::uint32_t ReadUint32LE(const std::uint8_t *src) {
	return static_cast<std::uint32_t>(src[0])
		| (static_cast<std::uint32_t>(src[1]) << 8)
		| (static_cast<std::uint32_t>(src[2]) << 16)
		| (static_cast<std::uint32_t>(src[3]) << 24);
}

struct PackedStorage final {
	std::string_view text;
	const std::vector<char> *entities = nullptr;
	std::vector<std::uint8_t> packed;
};

[[nodiscard]] PackedStorage PackTextAndEntities(
		const std::string &text,
		const std::vector<char> &entities) {
	static const std::vector<char> kEmptyEntities;
	const auto total = text.size() + entities.size();
	if (total < kPackMinBytes || total > kMaxPackedUncompressedBytes) {
		return { text, &entities, {} };
	}

	auto raw = std::string();
	raw.reserve(total);
	raw.append(text);
	if (!entities.empty()) {
		raw.append(entities.data(), entities.size());
	}

	const auto maxCompressed = LZ4_compressBound(static_cast<int>(total));
	if (maxCompressed <= 0) {
		return { text, &entities, {} };
	}

	auto packed = std::vector<std::uint8_t>(
		kPackHeaderBytes + static_cast<std::size_t>(maxCompressed));
	std::memcpy(packed.data(), kPackMagic.data(), kPackMagic.size());
	WriteUint32LE(packed.data() + 4, static_cast<std::uint32_t>(text.size()));
	WriteUint32LE(packed.data() + 8, static_cast<std::uint32_t>(entities.size()));

	const auto compressed = LZ4_compress_default(
		raw.data(),
		reinterpret_cast<char*>(packed.data() + kPackHeaderBytes),
		static_cast<int>(total),
		maxCompressed);
	if (compressed <= 0
		|| (kPackHeaderBytes + static_cast<std::size_t>(compressed) + kPackMinSavingsBytes) > total) {
		return { text, &entities, {} };
	}

	packed.resize(kPackHeaderBytes + static_cast<std::size_t>(compressed));
	return { std::string_view{}, &kEmptyEntities, std::move(packed) };
}

[[nodiscard]] bool ParsePackedHeader(
		const std::uint8_t *blob,
		int blobBytes,
		std::uint32_t &textLen,
		std::uint32_t &entitiesLen,
		std::size_t &totalLen) {
	if (!blob || blobBytes < static_cast<int>(kPackHeaderBytes)) {
		return false;
	}
	if (std::memcmp(blob, kPackMagic.data(), kPackMagic.size()) != 0) {
		return false;
	}
	textLen = ReadUint32LE(blob + 4);
	entitiesLen = ReadUint32LE(blob + 8);
	const auto sum = static_cast<std::uint64_t>(textLen)
		+ static_cast<std::uint64_t>(entitiesLen);
	if (sum > kMaxPackedUncompressedBytes) {
		return false;
	}
	totalLen = static_cast<std::size_t>(sum);
	return true;
}

[[nodiscard]] bool UnpackTextAndEntities(
		const std::uint8_t *blob,
		int blobBytes,
		std::string &text,
		std::vector<char> &entities) {
	std::uint32_t textLen = 0;
	std::uint32_t entitiesLen = 0;
	std::size_t totalLen = 0;
	if (!ParsePackedHeader(blob, blobBytes, textLen, entitiesLen, totalLen)) {
		return false;
	}
	if (totalLen == 0) {
		text.clear();
		entities.clear();
		return true;
	}
	auto raw = std::string(totalLen, '\0');
	const auto decoded = LZ4_decompress_safe(
		reinterpret_cast<const char*>(blob + kPackHeaderBytes),
		raw.data(),
		blobBytes - static_cast<int>(kPackHeaderBytes),
		static_cast<int>(totalLen));
	if (decoded != static_cast<int>(totalLen)) {
		return false;
	}
	text.assign(raw.data(), textLen);
	entities.assign(raw.data() + textLen, raw.data() + totalLen);
	return true;
}

[[nodiscard]] bool UnpackTextOnly(
		const std::uint8_t *blob,
		int blobBytes,
		std::string &text) {
	std::uint32_t textLen = 0;
	std::uint32_t entitiesLen = 0;
	std::size_t totalLen = 0;
	if (!ParsePackedHeader(blob, blobBytes, textLen, entitiesLen, totalLen)) {
		return false;
	}
	if (textLen == 0) {
		text.clear();
		return true;
	}
	text.resize(textLen);
	const auto decoded = LZ4_decompress_safe_partial(
		reinterpret_cast<const char*>(blob + kPackHeaderBytes),
		text.data(),
		blobBytes - static_cast<int>(kPackHeaderBytes),
		static_cast<int>(textLen),
		static_cast<int>(textLen));
	if (decoded != static_cast<int>(textLen)) {
		text.clear();
		return false;
	}
	return true;
}

template <typename Enum, std::size_t Size>
class StmtCache final {
public:
	sqlite3_stmt *get(sqlite3 *db, Enum id, const char *sql) {
		auto &slot = _stmts[static_cast<std::size_t>(id)];
		if (!slot) {
			slot = PrepareStmt(db, sql, true);
		}
		return slot.get();
	}

	void clear() {
		for (auto &slot : _stmts) {
			slot.reset();
		}
	}

private:
	std::array<StmtPtr, Size> _stmts;
};

enum class ReadStmt : int {
	EditedByMsgNone,
	EditedByMsgMin,
	EditedByMsgMax,
	EditedByMsgBoth,
	EditedByDialog,
	HasRevisions,
	DeletedAnyTopicNone,
	DeletedAnyTopicMin,
	DeletedAnyTopicMax,
	DeletedAnyTopicBoth,
	DeletedByTopicNone,
	DeletedByTopicMin,
	DeletedByTopicMax,
	DeletedByTopicBoth,
	DeletedFtsAnyTopic,
	DeletedFtsWithTopic,
	DeletedByDialog,
	ReadCounts,
	FallbackCountDeleted,
	FallbackCountEdited,
	OnlineEvents,
	HasWatchEvent,
	WatchEvents,
	AllFilters,
	SharedFilters,
	FiltersByDialog,
	AllExclusions,
	ExcludedByDialog,
	HasAnyFilter,
	HasScopedFilter,
	HasAnyExclusion,
	Count
};

enum class WriteStmt : int {
	InsertEdited,
	InsertDeletedFts,
	DeleteDeletedFtsByRowid,
	SelectDeletedFakeIdsByMsg,
	DeleteDeletedByMsg,
	DeleteDeletedFtsByDialog,
	DeleteDeletedByDialog,
	DeleteDeletedFtsByTopic,
	DeleteDeletedByTopic,
	HasDialogCounts,
	SeedDialogCounts,
	UpsertCountsAddDeleted,
	UpsertCountsAddEdited,
	DecrementDeletedCount,
	ResetDeletedCount,
	InsertOnline,
	SelectOnlineCutoff,
	PruneOnline,
	DeleteOnlineByDialog,
	InsertWatch,
	SelectWatchCutoff,
	PruneWatch,
	DeleteWatchByDialog,
	ReplaceFilter,
	DeleteExclByFilterId,
	DeleteFilterById,
	UpdateFilter,
	InsertExclusion,
	DeleteExclusionPair,
	DeleteAllFilters,
	DeleteAllExclusions,
	SelectBackfillBatch,
	SetMeta,
	Count
};

[[nodiscard]] const char *ReadSql(ReadStmt id) {
	switch (id) {
	case ReadStmt::EditedByMsgNone:
		return "SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM EditedMessage WHERE userId = ?1 AND dialogId = ?2 AND messageId = ?3 "
			"ORDER BY fakeId DESC LIMIT ?4";
	case ReadStmt::EditedByMsgMin:
		return "SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM EditedMessage WHERE userId = ?1 AND dialogId = ?2 AND messageId = ?3 AND fakeId > ?4 "
			"ORDER BY fakeId DESC LIMIT ?5";
	case ReadStmt::EditedByMsgMax:
		return "SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM EditedMessage WHERE userId = ?1 AND dialogId = ?2 AND messageId = ?3 AND fakeId < ?4 "
			"ORDER BY fakeId DESC LIMIT ?5";
	case ReadStmt::EditedByMsgBoth:
		return "SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM EditedMessage WHERE userId = ?1 AND dialogId = ?2 AND messageId = ?3 AND fakeId > ?4 AND fakeId < ?5 "
			"ORDER BY fakeId DESC LIMIT ?6";
	case ReadStmt::EditedByDialog:
		return "SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM EditedMessage WHERE userId = ?1 AND dialogId = ?2 "
			"ORDER BY fakeId DESC LIMIT ?3";
	case ReadStmt::HasRevisions:
		return "SELECT 1 FROM EditedMessage WHERE userId = ?1 AND dialogId = ?2 AND messageId = ?3 LIMIT 1";
	case ReadStmt::DeletedAnyTopicNone:
		return "SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2 "
			"ORDER BY messageId DESC LIMIT ?3";
	case ReadStmt::DeletedAnyTopicMin:
		return "SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2 AND messageId > ?3 "
			"ORDER BY messageId DESC LIMIT ?4";
	case ReadStmt::DeletedAnyTopicMax:
		return "SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2 AND messageId < ?3 "
			"ORDER BY messageId DESC LIMIT ?4";
	case ReadStmt::DeletedAnyTopicBoth:
		return "SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2 AND messageId > ?3 AND messageId < ?4 "
			"ORDER BY messageId DESC LIMIT ?5";
	case ReadStmt::DeletedByTopicNone:
		return "SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed FROM ("
			"SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2 AND topicId = ?3 ORDER BY messageId DESC LIMIT ?4"
			") UNION ALL SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed FROM ("
			"SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2 AND topicId = 0 ORDER BY messageId DESC LIMIT ?4"
			") ORDER BY messageId DESC LIMIT ?4";
	case ReadStmt::DeletedByTopicMin:
		return "SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed FROM ("
			"SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2 AND topicId = ?3 AND messageId > ?4 ORDER BY messageId DESC LIMIT ?5"
			") UNION ALL SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed FROM ("
			"SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2 AND topicId = 0 AND messageId > ?4 ORDER BY messageId DESC LIMIT ?5"
			") ORDER BY messageId DESC LIMIT ?5";
	case ReadStmt::DeletedByTopicMax:
		return "SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed FROM ("
			"SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2 AND topicId = ?3 AND messageId < ?4 ORDER BY messageId DESC LIMIT ?5"
			") UNION ALL SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed FROM ("
			"SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2 AND topicId = 0 AND messageId < ?4 ORDER BY messageId DESC LIMIT ?5"
			") ORDER BY messageId DESC LIMIT ?5";
	case ReadStmt::DeletedByTopicBoth:
		return "SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed FROM ("
			"SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2 AND topicId = ?3 AND messageId > ?4 AND messageId < ?5 ORDER BY messageId DESC LIMIT ?6"
			") UNION ALL SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed FROM ("
			"SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2 AND topicId = 0 AND messageId > ?4 AND messageId < ?5 ORDER BY messageId DESC LIMIT ?6"
			") ORDER BY messageId DESC LIMIT ?6";
	case ReadStmt::DeletedFtsAnyTopic:
		return "SELECT d.fakeId, d.userId, d.dialogId, d.groupedId, d.peerId, d.fromId, d.topicId, d.messageId, "
			"d.date, d.flags, d.editDate, d.views, d.postAuthor, d.entityCreateDate, d.text, d.textEntities, d.packed "
			"FROM DeletedMessageFts f "
			"JOIN DeletedMessage d ON d.fakeId = f.rowid "
			"WHERE DeletedMessageFts MATCH ?1 AND d.userId = ?2 AND d.dialogId = ?3 "
			"AND (?4 = 0 OR d.messageId > ?5) AND (?6 = 0 OR d.messageId < ?7) "
			"ORDER BY d.messageId DESC LIMIT ?8";
	case ReadStmt::DeletedFtsWithTopic:
		return "SELECT d.fakeId, d.userId, d.dialogId, d.groupedId, d.peerId, d.fromId, d.topicId, d.messageId, "
			"d.date, d.flags, d.editDate, d.views, d.postAuthor, d.entityCreateDate, d.text, d.textEntities, d.packed "
			"FROM DeletedMessageFts f "
			"JOIN DeletedMessage d ON d.fakeId = f.rowid "
			"WHERE DeletedMessageFts MATCH ?1 AND d.userId = ?2 AND d.dialogId = ?3 "
			"AND (d.topicId = ?4 OR d.topicId = 0) "
			"AND (?5 = 0 OR d.messageId > ?6) AND (?7 = 0 OR d.messageId < ?8) "
			"ORDER BY d.messageId DESC LIMIT ?9";
	case ReadStmt::DeletedByDialog:
		return "SELECT fakeId, userId, dialogId, groupedId, peerId, fromId, topicId, messageId, "
			"date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed "
			"FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2 "
			"ORDER BY fakeId DESC LIMIT ?3";
	case ReadStmt::ReadCounts:
		return "SELECT deletedCount, editedCount FROM DialogMessageCounts WHERE userId = ?1 AND dialogId = ?2";
	case ReadStmt::FallbackCountDeleted:
		return "SELECT COUNT(*) FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2";
	case ReadStmt::FallbackCountEdited:
		return "SELECT COUNT(*) FROM EditedMessage WHERE userId = ?1 AND dialogId = ?2";
	case ReadStmt::OnlineEvents:
		return "SELECT fakeId, userId, dialogId, peerId, online, at "
			"FROM OnlineEvent WHERE userId = ?1 AND dialogId = ?2 ORDER BY fakeId DESC LIMIT ?3";
	case ReadStmt::HasWatchEvent:
		return "SELECT 1 FROM WatchEvent WHERE userId = ?1 AND dialogId = ?2 AND kind = ?3 AND messageId = ?4 LIMIT 1";
	case ReadStmt::WatchEvents:
		return "SELECT fakeId, userId, dialogId, peerId, otherPeerId, kind, messageId, at, title, extra "
			"FROM WatchEvent WHERE userId = ?1 AND dialogId = ?2 ORDER BY at DESC, fakeId DESC LIMIT ?3";
	case ReadStmt::AllFilters:
		return "SELECT id, text, enabled, reversed, caseInsensitive, dialogId FROM RegexFilter";
	case ReadStmt::SharedFilters:
		return "SELECT id, text, enabled, reversed, caseInsensitive, dialogId FROM RegexFilter WHERE dialogId IS NULL";
	case ReadStmt::FiltersByDialog:
		return "SELECT id, text, enabled, reversed, caseInsensitive, dialogId FROM RegexFilter WHERE dialogId = ?1";
	case ReadStmt::AllExclusions:
		return "SELECT fakeId, dialogId, filterId FROM RegexFilterGlobalExclusion";
	case ReadStmt::ExcludedByDialog:
		return "SELECT f.id, f.text, f.enabled, f.reversed, f.caseInsensitive, f.dialogId "
			"FROM RegexFilter f WHERE EXISTS ("
			"SELECT 1 FROM RegexFilterGlobalExclusion e WHERE e.dialogId = ?1 AND e.filterId = f.id)";
	case ReadStmt::HasAnyFilter:
		return "SELECT 1 FROM RegexFilter LIMIT 1";
	case ReadStmt::HasScopedFilter:
		return "SELECT 1 FROM RegexFilter WHERE dialogId IS NOT NULL LIMIT 1";
	case ReadStmt::HasAnyExclusion:
		return "SELECT 1 FROM RegexFilterGlobalExclusion LIMIT 1";
	case ReadStmt::Count:
		break;
	}
	return "";
}

[[nodiscard]] const char *WriteSql(WriteStmt id) {
	switch (id) {
	case WriteStmt::InsertEdited:
		return "INSERT INTO EditedMessage "
			"(userId, dialogId, groupedId, peerId, fromId, topicId, messageId, date, flags, editDate, views, postAuthor, entityCreateDate, text, textEntities, packed) "
			"VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)";
	case WriteStmt::InsertDeletedFts:
		return "INSERT OR REPLACE INTO DeletedMessageFts (rowid, body) VALUES (?1, ?2)";
	case WriteStmt::DeleteDeletedFtsByRowid:
		return "DELETE FROM DeletedMessageFts WHERE rowid = ?1";
	case WriteStmt::SelectDeletedFakeIdsByMsg:
		return "SELECT fakeId FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2 AND messageId = ?3";
	case WriteStmt::DeleteDeletedByMsg:
		return "DELETE FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2 AND messageId = ?3";
	case WriteStmt::DeleteDeletedFtsByDialog:
		return "DELETE FROM DeletedMessageFts WHERE rowid IN (SELECT fakeId FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2)";
	case WriteStmt::DeleteDeletedByDialog:
		return "DELETE FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2";
	case WriteStmt::DeleteDeletedFtsByTopic:
		return "DELETE FROM DeletedMessageFts WHERE rowid IN (SELECT fakeId FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2 AND topicId = ?3)";
	case WriteStmt::DeleteDeletedByTopic:
		return "DELETE FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2 AND topicId = ?3";
	case WriteStmt::HasDialogCounts:
		return "SELECT 1 FROM DialogMessageCounts WHERE userId = ?1 AND dialogId = ?2 LIMIT 1";
	case WriteStmt::SeedDialogCounts:
		return "INSERT OR IGNORE INTO DialogMessageCounts (userId, dialogId, deletedCount, editedCount) "
			"VALUES (?1, ?2, "
			"(SELECT COUNT(*) FROM DeletedMessage WHERE userId = ?1 AND dialogId = ?2), "
			"(SELECT COUNT(*) FROM EditedMessage WHERE userId = ?1 AND dialogId = ?2))";
	case WriteStmt::UpsertCountsAddDeleted:
		return "INSERT INTO DialogMessageCounts (userId, dialogId, deletedCount, editedCount) "
			"VALUES (?1, ?2, ?3, 0) "
			"ON CONFLICT(userId, dialogId) DO UPDATE SET deletedCount = deletedCount + excluded.deletedCount";
	case WriteStmt::UpsertCountsAddEdited:
		return "INSERT INTO DialogMessageCounts (userId, dialogId, deletedCount, editedCount) "
			"VALUES (?1, ?2, 0, ?3) "
			"ON CONFLICT(userId, dialogId) DO UPDATE SET editedCount = editedCount + excluded.editedCount";
	case WriteStmt::DecrementDeletedCount:
		return "UPDATE DialogMessageCounts SET deletedCount = MAX(0, deletedCount - ?3) WHERE userId = ?1 AND dialogId = ?2";
	case WriteStmt::ResetDeletedCount:
		return "INSERT INTO DialogMessageCounts (userId, dialogId, deletedCount, editedCount) "
			"VALUES (?1, ?2, 0, 0) "
			"ON CONFLICT(userId, dialogId) DO UPDATE SET deletedCount = 0";
	case WriteStmt::InsertOnline:
		return "INSERT INTO OnlineEvent (userId, dialogId, peerId, online, at) VALUES (?1, ?2, ?3, ?4, ?5)";
	case WriteStmt::SelectOnlineCutoff:
		return "SELECT fakeId FROM OnlineEvent WHERE userId = ?1 AND dialogId = ?2 ORDER BY fakeId DESC LIMIT 1 OFFSET ?3";
	case WriteStmt::PruneOnline:
		return "DELETE FROM OnlineEvent WHERE userId = ?1 AND dialogId = ?2 AND fakeId <= ?3";
	case WriteStmt::DeleteOnlineByDialog:
		return "DELETE FROM OnlineEvent WHERE userId = ?1 AND dialogId = ?2";
	case WriteStmt::InsertWatch:
		return "INSERT INTO WatchEvent (userId, dialogId, peerId, otherPeerId, kind, messageId, at, title, extra) "
			"VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)";
	case WriteStmt::SelectWatchCutoff:
		return "SELECT fakeId FROM WatchEvent WHERE userId = ?1 AND dialogId = ?2 ORDER BY fakeId DESC LIMIT 1 OFFSET ?3";
	case WriteStmt::PruneWatch:
		return "DELETE FROM WatchEvent WHERE userId = ?1 AND dialogId = ?2 AND fakeId <= ?3";
	case WriteStmt::DeleteWatchByDialog:
		return "DELETE FROM WatchEvent WHERE userId = ?1 AND dialogId = ?2";
	case WriteStmt::ReplaceFilter:
		return "INSERT OR REPLACE INTO RegexFilter (id, text, enabled, reversed, caseInsensitive, dialogId) "
			"VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
	case WriteStmt::DeleteExclByFilterId:
		return "DELETE FROM RegexFilterGlobalExclusion WHERE filterId = ?1";
	case WriteStmt::DeleteFilterById:
		return "DELETE FROM RegexFilter WHERE id = ?1";
	case WriteStmt::UpdateFilter:
		return "UPDATE RegexFilter SET text = ?1, enabled = ?2, reversed = ?3, caseInsensitive = ?4, dialogId = ?5 WHERE id = ?6";
	case WriteStmt::InsertExclusion:
		return "INSERT INTO RegexFilterGlobalExclusion (dialogId, filterId) VALUES (?1, ?2)";
	case WriteStmt::DeleteExclusionPair:
		return "DELETE FROM RegexFilterGlobalExclusion WHERE filterId = ?1 AND dialogId = ?2";
	case WriteStmt::DeleteAllFilters:
		return "DELETE FROM RegexFilter";
	case WriteStmt::DeleteAllExclusions:
		return "DELETE FROM RegexFilterGlobalExclusion";
	case WriteStmt::SelectBackfillBatch:
		return "SELECT fakeId, userId, dialogId, text, packed FROM DeletedMessage "
			"WHERE fakeId < ?1 ORDER BY fakeId DESC LIMIT ?2";
	case WriteStmt::SetMeta:
		return "INSERT OR REPLACE INTO LuxuryMeta (key, value) VALUES (?1, ?2)";
	case WriteStmt::Count:
		break;
	}
	return "";
}

struct RevisionKey final {
	ID userId = 0;
	ID dialogId = 0;
	ID messageId = 0;

	bool operator==(const RevisionKey &other) const noexcept = default;
};

struct RevisionKeyHash final {
	std::size_t operator()(const RevisionKey &key) const noexcept {
		const auto h1 = std::hash<ID>{}(key.userId);
		const auto h2 = std::hash<ID>{}(key.dialogId);
		const auto h3 = std::hash<ID>{}(key.messageId);
		auto seed = h1;
		seed ^= h2 + 0x9e3779b97f4a7c15ULL + (seed << 6U) + (seed >> 2U);
		seed ^= h3 + 0x9e3779b97f4a7c15ULL + (seed << 6U) + (seed >> 2U);
		return seed;
	}
};

enum class LegacyColumnKind {
	IntZero,
	EmptyText,
	EmptyBlob,
};

// State shared across threads.
std::atomic<bool> Ready{ false };
std::atomic<bool> ShuttingDown{ false };
std::atomic<bool> FtsReady{ false };
std::atomic<bool> CountsSeededAll{ false };
std::atomic<bool> FilterFlagsKnown{ false };
std::atomic<bool> CachedHasFilters{ false };
std::atomic<bool> CachedHasPerDialogFilters{ false };
std::atomic<std::uint64_t> DbEpoch{ 0 };

std::mutex PendingRevisionsMutex;
std::unordered_map<RevisionKey, int, RevisionKeyHash> PendingRevisions;

// Writer state guarded by WriteMutex.
std::mutex WriteMutex;
sqlite3 *WriteDb = nullptr;
StmtCache<WriteStmt, static_cast<std::size_t>(WriteStmt::Count)> WriteStmts;
StmtPtr InsertDeletedStmt;
std::string InsertDeletedSql;
bool ConvergeFailed = false;
bool BackfillScheduled = false;
ID FtsBackfillNextId = 0;

// Thread-local read-only connection registry so shutdown/recovery can close
// every open SQLite handle cleanly without leaving Windows file locks behind.
struct ReaderSlot;

struct ReaderRegistry final {
	std::mutex mutex;
	std::vector<ReaderSlot*> slots;
};

[[nodiscard]] std::shared_ptr<ReaderRegistry> AcquireReaderRegistry() {
	static auto *const instance = new std::shared_ptr<ReaderRegistry>(
		std::make_shared<ReaderRegistry>());
	return *instance;
}

struct ReaderSlot final {
	std::mutex mutex;
	sqlite3 *db = nullptr;
	std::uint64_t epoch = 0;
	StmtCache<ReadStmt, static_cast<std::size_t>(ReadStmt::Count)> stmts;
	std::shared_ptr<ReaderRegistry> registry;
	bool registered = false;

	~ReaderSlot();

	void closeLocked() {
		stmts.clear();
		if (db) {
			sqlite3_close(db);
			db = nullptr;
		}
		epoch = 0;
	}
};

ReaderSlot::~ReaderSlot() {
	if (registered && registry) {
		const auto registryLock = std::lock_guard(registry->mutex);
		std::erase(registry->slots, this);
		registered = false;
	}
	const auto slotLock = std::lock_guard(mutex);
	closeLocked();
}

void CloseAllReaders() {
	const auto registry = AcquireReaderRegistry();
	auto snapshot = std::vector<ReaderSlot*>();
	{
		const auto lock = std::lock_guard(registry->mutex);
		snapshot = registry->slots;
	}
	for (auto *slot : snapshot) {
		const auto slotLock = std::lock_guard(slot->mutex);
		slot->closeLocked();
	}
}

void CloseWriterLocked() {
	WriteStmts.clear();
	InsertDeletedStmt.reset();
	InsertDeletedSql.clear();
	BackfillScheduled = false;
	FtsBackfillNextId = 0;
	if (WriteDb) {
		sqlite3_close(WriteDb);
		WriteDb = nullptr;
	}
}

class ReaderGuard final {
public:
	ReaderGuard() {
		if (!Ready.load(std::memory_order_acquire)) {
			return;
		}
		thread_local ReaderSlot slot;
		const auto targetEpoch = DbEpoch.load(std::memory_order_acquire);
		std::unique_lock<std::mutex> lock(slot.mutex);
		if (!Ready.load(std::memory_order_acquire)) {
			return;
		}
		if (!slot.registered) {
			const auto registry = AcquireReaderRegistry();
			const auto registryLock = std::lock_guard(registry->mutex);
			if (!slot.registered) {
				slot.registry = registry;
				registry->slots.push_back(&slot);
				slot.registered = true;
			}
		}
		if (slot.db && slot.epoch != targetEpoch) {
			slot.closeLocked();
		}
		if (!slot.db) {
			sqlite3 *raw = nullptr;
			const auto rc = sqlite3_open_v2(
				kDatabasePath,
				&raw,
				SQLITE_OPEN_READONLY | SQLITE_OPEN_NOMUTEX,
				nullptr);
			if (rc != SQLITE_OK) {
				if (raw) {
					sqlite3_close(raw);
				}
				return;
			}
			try {
				ConfigureConnection(raw);
				ExecSql(raw,
					"PRAGMA query_only = ON;"
					"PRAGMA cache_size = -32768;"
					"PRAGMA mmap_size = 268435456;"
					"PRAGMA temp_store = MEMORY;");
			} catch (...) {
				sqlite3_close(raw);
				return;
			}
			slot.db = raw;
			slot.epoch = targetEpoch;
		}
		_slot = &slot;
		_lock = std::move(lock);
	}

	[[nodiscard]] explicit operator bool() const noexcept {
		return _slot != nullptr && _slot->db != nullptr;
	}
	[[nodiscard]] sqlite3 *db() const noexcept {
		return _slot->db;
	}
	[[nodiscard]] sqlite3_stmt *stmt(ReadStmt id) {
		return _slot->stmts.get(_slot->db, id, ReadSql(id));
	}

private:
	ReaderSlot *_slot = nullptr;
	std::unique_lock<std::mutex> _lock;
};

[[nodiscard]] std::string EncodeDialogScopeTag(ID userId, ID dialogId) {
	// Mix (userId, dialogId) into 48 bits encoded as 4 BMP Private-Use
	// codepoints (U+E000..U+EFFF, 4096^3 = 68.7B unique trigrams) so FTS5
	// scopes lookups to one dialog with 2 non-natural trigrams instead of
	// indexing shared zero-padded hex substrings across every chat.
	auto mix = [](std::uint64_t x) noexcept {
		x += 0x9e3779b97f4a7c15ULL;
		x = (x ^ (x >> 30)) * 0xbf58476d1ce4e5b9ULL;
		x = (x ^ (x >> 27)) * 0x94d049bb133111ebULL;
		return x ^ (x >> 31);
	};
	const auto u = static_cast<std::uint64_t>(userId);
	const auto d = static_cast<std::uint64_t>(dialogId);
	const auto h = mix(u ^ ((d << 23) | (d >> 41)) ^ mix(d));
	auto out = std::string();
	out.reserve(12);
	for (int i = 0; i != 4; ++i) {
		const auto cp = static_cast<std::uint32_t>(
			0xE000U + ((h >> (i * 12)) & 0xFFFU));
		out.push_back(static_cast<char>(0xE0U | (cp >> 12)));
		out.push_back(static_cast<char>(0x80U | ((cp >> 6) & 0x3FU)));
		out.push_back(static_cast<char>(0x80U | (cp & 0x3FU)));
	}
	return out;
}

[[nodiscard]] std::string FormatFtsBody(
		ID userId,
		ID dialogId,
		std::string_view text) {
	const auto tag = EncodeDialogScopeTag(userId, dialogId);
	auto out = std::string();
	out.reserve(tag.size() + 1 + text.size());
	out.append(tag);
	out.push_back(' ');
	out.append(text);
	return out;
}

[[nodiscard]] bool CollectUtf8CodepointStarts(
		std::string_view text,
		std::vector<std::size_t> &starts) {
	starts.clear();
	starts.reserve(text.size() + 1);
	std::size_t i = 0;
	const auto n = text.size();
	while (i < n) {
		starts.push_back(i);
		const auto b0 = static_cast<unsigned char>(text[i]);
		if (b0 == 0) {
			return false;
		} else if (b0 < 0x80U) {
			i += 1;
		} else if ((b0 & 0xE0U) == 0xC0U) {
			if (i + 1 >= n || b0 < 0xC2U) {
				return false;
			}
			const auto b1 = static_cast<unsigned char>(text[i + 1]);
			if ((b1 & 0xC0U) != 0x80U) {
				return false;
			}
			i += 2;
		} else if ((b0 & 0xF0U) == 0xE0U) {
			if (i + 2 >= n) {
				return false;
			}
			const auto b1 = static_cast<unsigned char>(text[i + 1]);
			const auto b2 = static_cast<unsigned char>(text[i + 2]);
			if ((b1 & 0xC0U) != 0x80U || (b2 & 0xC0U) != 0x80U) {
				return false;
			}
			const auto cp = (std::uint32_t(b0 & 0x0FU) << 12)
				| (std::uint32_t(b1 & 0x3FU) << 6)
				| std::uint32_t(b2 & 0x3FU);
			if (cp < 0x800U || (cp >= 0xD800U && cp <= 0xDFFFU)) {
				return false;
			}
			i += 3;
		} else if ((b0 & 0xF8U) == 0xF0U) {
			if (i + 3 >= n || b0 > 0xF4U) {
				return false;
			}
			const auto b1 = static_cast<unsigned char>(text[i + 1]);
			const auto b2 = static_cast<unsigned char>(text[i + 2]);
			const auto b3 = static_cast<unsigned char>(text[i + 3]);
			if ((b1 & 0xC0U) != 0x80U
				|| (b2 & 0xC0U) != 0x80U
				|| (b3 & 0xC0U) != 0x80U) {
				return false;
			}
			const auto cp = (std::uint32_t(b0 & 0x07U) << 18)
				| (std::uint32_t(b1 & 0x3FU) << 12)
				| (std::uint32_t(b2 & 0x3FU) << 6)
				| std::uint32_t(b3 & 0x3FU);
			if (cp < 0x10000U || cp > 0x10FFFFU) {
				return false;
			}
			i += 4;
		} else {
			return false;
		}
	}
	starts.push_back(n);
	return true;
}

[[nodiscard]] bool IsPureAscii(std::string_view text) {
	for (const unsigned char ch : text) {
		if (ch >= 0x80U) {
			return false;
		}
	}
	return true;
}

[[nodiscard]] bool ContainsAsciiCaseInsensitive(
		std::string_view haystack,
		std::string_view needle) {
	if (needle.empty()) {
		return true;
	}
	const auto it = std::search(
		haystack.begin(),
		haystack.end(),
		needle.begin(),
		needle.end(),
		[](unsigned char a, unsigned char b) {
			const auto la = (a >= 'A' && a <= 'Z') ? static_cast<unsigned char>(a + ('a' - 'A')) : a;
			const auto lb = (b >= 'A' && b <= 'Z') ? static_cast<unsigned char>(b + ('a' - 'A')) : b;
			return la == lb;
		});
	return it != haystack.end();
}

struct SearchMatcher final {
	std::string_view needleRaw;
	bool needleAscii = false;
	QString needleQ;

	explicit SearchMatcher(std::string_view query)
		: needleRaw(query)
		, needleAscii(IsPureAscii(query))
		, needleQ(QString::fromUtf8(
			query.data(),
			static_cast<int>(query.size()))) {
	}

	[[nodiscard]] bool matches(std::string_view haystack) const {
		if (needleAscii && IsPureAscii(haystack)) {
			return ContainsAsciiCaseInsensitive(haystack, needleRaw);
		}
		return QString::fromUtf8(
			haystack.data(),
			static_cast<int>(haystack.size())).contains(
				needleQ,
				Qt::CaseInsensitive);
	}
};

void AppendFtsPhrase(std::string &out, std::string_view phrase) {
	out.push_back('"');
	for (const char ch : phrase) {
		if (ch == '"') {
			out.push_back('"');
		}
		out.push_back(ch);
	}
	out.push_back('"');
}

[[nodiscard]] std::optional<std::string> BuildFtsMatchQuery(
		ID userId,
		ID dialogId,
		std::string_view query) {
	auto starts = std::vector<std::size_t>();
	if (!CollectUtf8CodepointStarts(query, starts) || starts.size() < 4) {
		return std::nullopt;
	}
	const auto totalTrigrams = starts.size() - 3;
	auto trigrams = std::vector<std::string_view>();
	constexpr std::size_t kMaxSampledTrigrams = 6;
	trigrams.reserve(std::min(totalTrigrams, kMaxSampledTrigrams));
	auto pushUnique = [&](std::size_t idx) {
		const auto slice = query.substr(starts[idx], starts[idx + 3] - starts[idx]);
		if (std::find(trigrams.begin(), trigrams.end(), slice) == trigrams.end()) {
			trigrams.push_back(slice);
		}
	};
	if (totalTrigrams <= kMaxSampledTrigrams) {
		for (std::size_t i = 0; i != totalTrigrams; ++i) {
			pushUnique(i);
		}
	} else {
		for (std::size_t k = 0; k != kMaxSampledTrigrams; ++k) {
			const auto idx = (k * (totalTrigrams - 1)) / (kMaxSampledTrigrams - 1);
			pushUnique(idx);
		}
	}

	const auto scopeTag = EncodeDialogScopeTag(userId, dialogId);
	auto expr = std::string();
	expr.reserve(32 + trigrams.size() * 16);
	AppendFtsPhrase(expr, std::string_view(scopeTag).substr(0, 9));
	expr.append(" AND ");
	AppendFtsPhrase(expr, std::string_view(scopeTag).substr(3, 9));
	for (const auto tri : trigrams) {
		expr.append(" AND ");
		AppendFtsPhrase(expr, tri);
	}
	return expr;
}

void ReadMessageBase(sqlite3_stmt *stmt, LuxuryMessageBase &out) {
	out.fakeId = sqlite3_column_int64(stmt, 0);
	out.userId = sqlite3_column_int64(stmt, 1);
	out.dialogId = sqlite3_column_int64(stmt, 2);
	out.groupedId = sqlite3_column_int64(stmt, 3);
	out.peerId = sqlite3_column_int64(stmt, 4);
	out.fromId = sqlite3_column_int64(stmt, 5);
	out.topicId = sqlite3_column_int64(stmt, 6);
	out.messageId = sqlite3_column_int64(stmt, 7);
	out.date = sqlite3_column_int(stmt, 8);
	out.flags = sqlite3_column_int(stmt, 9);
	out.editDate = sqlite3_column_int(stmt, 10);
	out.views = sqlite3_column_int(stmt, 11);
	out.postAuthor = ReadText(stmt, 12);
	out.entityCreateDate = sqlite3_column_int(stmt, 13);

	const auto packedBytes = sqlite3_column_bytes(stmt, 16);
	if (packedBytes > 0) {
		const auto *packedPtr = reinterpret_cast<const std::uint8_t*>(
			sqlite3_column_blob(stmt, 16));
		if (!UnpackTextAndEntities(
				packedPtr,
				packedBytes,
				out.text,
				out.textEntities)) {
			LOG(("Database: failed to unpack compressed message %1").arg(out.fakeId));
			out.text.clear();
			out.textEntities.clear();
		}
	} else {
		out.text = ReadText(stmt, 14);
		out.textEntities = ReadBlob(stmt, 15);
	}
}

[[nodiscard]] bool RowMatchesSearch(
		sqlite3_stmt *stmt,
		const SearchMatcher &matcher,
		std::string &scratchText) {
	const auto packedBytes = sqlite3_column_bytes(stmt, 16);
	if (packedBytes > 0) {
		const auto *packedPtr = reinterpret_cast<const std::uint8_t*>(
			sqlite3_column_blob(stmt, 16));
		if (!UnpackTextOnly(packedPtr, packedBytes, scratchText)) {
			return false;
		}
		return matcher.matches(scratchText);
	}
	return matcher.matches(ReadTextView(stmt, 14));
}

void BindMessageInsert(
		sqlite3_stmt *stmt,
		const LuxuryMessageBase &message,
		const PackedStorage &packed) {
	sqlite3_bind_int64(stmt, 1, message.userId);
	sqlite3_bind_int64(stmt, 2, message.dialogId);
	sqlite3_bind_int64(stmt, 3, message.groupedId);
	sqlite3_bind_int64(stmt, 4, message.peerId);
	sqlite3_bind_int64(stmt, 5, message.fromId);
	sqlite3_bind_int64(stmt, 6, message.topicId);
	sqlite3_bind_int64(stmt, 7, message.messageId);
	sqlite3_bind_int(stmt, 8, message.date);
	sqlite3_bind_int(stmt, 9, message.flags);
	sqlite3_bind_int(stmt, 10, message.editDate);
	sqlite3_bind_int(stmt, 11, message.views);
	BindText(stmt, 12, message.postAuthor);
	sqlite3_bind_int(stmt, 13, message.entityCreateDate);
	BindText(stmt, 14, packed.text);
	BindBlob(stmt, 15, *packed.entities);
	BindBlobBytes(stmt, 16, packed.packed);
}

[[nodiscard]] RegexFilter ReadRegexFilter(sqlite3_stmt *stmt) {
	RegexFilter filter;
	filter.id = ReadBlob(stmt, 0);
	filter.text = ReadText(stmt, 1);
	filter.enabled = sqlite3_column_int(stmt, 2) != 0;
	filter.reversed = sqlite3_column_int(stmt, 3) != 0;
	filter.caseInsensitive = sqlite3_column_int(stmt, 4) != 0;
	if (sqlite3_column_type(stmt, 5) != SQLITE_NULL) {
		filter.dialogId = sqlite3_column_int64(stmt, 5);
	}
	return filter;
}

void BindOptionalDialogId(
		sqlite3_stmt *stmt,
		int index,
		const std::optional<ID> &dialogId) {
	if (dialogId.has_value()) {
		sqlite3_bind_int64(stmt, index, *dialogId);
	} else {
		sqlite3_bind_null(stmt, index);
	}
}

[[nodiscard]] bool MoveCurrentDatabase() {
	const auto time = base::unixtime::now();
	const auto source = u"./tdata/ayudata.db"_q;
	auto target = u"./tdata/ayudata_%1.db"_q.arg(time);
	for (auto index = 2
		; QFile::exists(target)
		|| QFile::exists(target + u"-shm"_q)
		|| QFile::exists(target + u"-wal"_q)
		; ++index) {
		target = u"./tdata/ayudata_%1_%2.db"_q.arg(time).arg(index);
	}
	const auto files = std::array{
		std::pair(source + u"-shm"_q, target + u"-shm"_q),
		std::pair(source + u"-wal"_q, target + u"-wal"_q),
		std::pair(source, target),
	};
	auto moved = std::vector<std::pair<QString, QString>>();
	for (const auto &[from, to] : files) {
		if (!QFile::exists(from)) {
			continue;
		}
		if (QFile::rename(from, to)) {
			moved.emplace_back(from, to);
			continue;
		}
		LOG(("Failed to preserve database file: %1").arg(from));
		for (auto i = moved.rbegin(); i != moved.rend(); ++i) {
			if (!QFile::rename(i->second, i->first)) {
				LOG(("Failed to roll back database file: %1").arg(i->first));
			}
		}
		return false;
	}
	return true;
}

struct ColumnMetadata final {
	std::string name;
	std::string type;
	bool notNull = false;
	bool hasDefault = false;
};

[[nodiscard]] std::string ToAsciiUpper(std::string_view value) {
	auto out = std::string(value);
	for (auto &ch : out) {
		const auto u = static_cast<unsigned char>(ch);
		if (u >= 'a' && u <= 'z') {
			ch = static_cast<char>(u - ('a' - 'A'));
		}
	}
	return out;
}

[[nodiscard]] std::vector<ColumnMetadata> InspectTableColumns(
		sqlite3 *db,
		const std::string &table) {
	const auto sql = "PRAGMA table_xinfo(" + QuoteIdentifier(table) + ")";
	const auto stmt = PrepareStmt(db, sql.c_str());
	auto result = std::vector<ColumnMetadata>();
	while (true) {
		const auto status = sqlite3_step(stmt.get());
		if (status == SQLITE_DONE) {
			return result;
		} else if (status != SQLITE_ROW) {
			ThrowSqliteError(db, "PRAGMA table_xinfo");
		}
		if (sqlite3_column_int(stmt.get(), 6) != 0) {
			throw std::runtime_error(
				"Unexpected generated or hidden " + table + " column.");
		}
		ColumnMetadata meta;
		meta.name = ReadText(stmt.get(), 1);
		meta.type = ToAsciiUpper(ReadTextView(stmt.get(), 2));
		meta.notNull = sqlite3_column_int(stmt.get(), 3) != 0;
		meta.hasDefault = sqlite3_column_type(stmt.get(), 4) != SQLITE_NULL;
		result.push_back(std::move(meta));
	}
}

enum class ExpectedType {
	Integer,
	Text,
	Blob,
};

[[nodiscard]] bool TypeMatchesExpected(
		std::string_view declaredUpper,
		ExpectedType expected) {
	switch (expected) {
	case ExpectedType::Integer:
		return declaredUpper.find("INT") != std::string_view::npos;
	case ExpectedType::Text:
		return declaredUpper.find("TEXT") != std::string_view::npos
			|| declaredUpper.find("CHAR") != std::string_view::npos
			|| declaredUpper.find("CLOB") != std::string_view::npos;
	case ExpectedType::Blob:
		return declaredUpper.empty()
			|| declaredUpper.find("BLOB") != std::string_view::npos;
	}
	return false;
}

struct KnownColumnSpec final {
	const char *name = nullptr;
	ExpectedType expectedType = ExpectedType::Integer;
	const char *definition = nullptr;
	bool required = true;
	bool legacy = false;
	LegacyColumnKind legacyKind = LegacyColumnKind::EmptyText;
};

[[nodiscard]] const std::vector<KnownColumnSpec> &MessageColumnSpecs() {
	static const auto specs = std::vector<KnownColumnSpec>{
		{ "fakeId", ExpectedType::Integer, "INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL", true, false, LegacyColumnKind::IntZero },
		{ "userId", ExpectedType::Integer, "INTEGER NOT NULL", true, false, LegacyColumnKind::IntZero },
		{ "dialogId", ExpectedType::Integer, "INTEGER NOT NULL", true, false, LegacyColumnKind::IntZero },
		{ "groupedId", ExpectedType::Integer, "INTEGER NOT NULL", true, false, LegacyColumnKind::IntZero },
		{ "peerId", ExpectedType::Integer, "INTEGER NOT NULL", true, false, LegacyColumnKind::IntZero },
		{ "fromId", ExpectedType::Integer, "INTEGER NOT NULL", true, false, LegacyColumnKind::IntZero },
		{ "topicId", ExpectedType::Integer, "INTEGER NOT NULL", true, false, LegacyColumnKind::IntZero },
		{ "messageId", ExpectedType::Integer, "INTEGER NOT NULL", true, false, LegacyColumnKind::IntZero },
		{ "date", ExpectedType::Integer, "INTEGER NOT NULL", true, false, LegacyColumnKind::IntZero },
		{ "flags", ExpectedType::Integer, "INTEGER NOT NULL", true, false, LegacyColumnKind::IntZero },
		{ "editDate", ExpectedType::Integer, "INTEGER NOT NULL", true, false, LegacyColumnKind::IntZero },
		{ "views", ExpectedType::Integer, "INTEGER NOT NULL", true, false, LegacyColumnKind::IntZero },
		{ "postAuthor", ExpectedType::Text, "TEXT NOT NULL DEFAULT ''", false, false, LegacyColumnKind::EmptyText },
		{ "entityCreateDate", ExpectedType::Integer, "INTEGER NOT NULL", true, false, LegacyColumnKind::IntZero },
		{ "text", ExpectedType::Text, "TEXT NOT NULL", true, false, LegacyColumnKind::EmptyText },
		{ "textEntities", ExpectedType::Blob, "BLOB NOT NULL", true, false, LegacyColumnKind::EmptyBlob },
		{ "packed", ExpectedType::Blob, "BLOB NOT NULL DEFAULT x''", false, false, LegacyColumnKind::EmptyBlob },
		// Legacy AyuGram columns preserved without rewriting huge DeletedMessage tables.
		{ "fwdFlags", ExpectedType::Integer, nullptr, false, true, LegacyColumnKind::IntZero },
		{ "fwdFromId", ExpectedType::Integer, nullptr, false, true, LegacyColumnKind::IntZero },
		{ "fwdName", ExpectedType::Text, nullptr, false, true, LegacyColumnKind::EmptyText },
		{ "fwdDate", ExpectedType::Integer, nullptr, false, true, LegacyColumnKind::IntZero },
		{ "fwdPostAuthor", ExpectedType::Text, nullptr, false, true, LegacyColumnKind::EmptyText },
		{ "replyFlags", ExpectedType::Integer, nullptr, false, true, LegacyColumnKind::IntZero },
		{ "replyMessageId", ExpectedType::Integer, nullptr, false, true, LegacyColumnKind::IntZero },
		{ "replyPeerId", ExpectedType::Integer, nullptr, false, true, LegacyColumnKind::IntZero },
		{ "replyTopId", ExpectedType::Integer, nullptr, false, true, LegacyColumnKind::IntZero },
		{ "replyForumTopic", ExpectedType::Integer, nullptr, false, true, LegacyColumnKind::IntZero },
		{ "replySerialized", ExpectedType::Blob, nullptr, false, true, LegacyColumnKind::EmptyBlob },
		{ "mediaPath", ExpectedType::Text, nullptr, false, true, LegacyColumnKind::EmptyText },
		{ "hqThumbPath", ExpectedType::Text, nullptr, false, true, LegacyColumnKind::EmptyText },
		{ "documentType", ExpectedType::Integer, nullptr, false, true, LegacyColumnKind::IntZero },
		{ "documentSerialized", ExpectedType::Blob, nullptr, false, true, LegacyColumnKind::EmptyBlob },
		{ "thumbsSerialized", ExpectedType::Blob, nullptr, false, true, LegacyColumnKind::EmptyBlob },
		{ "documentAttributesSerialized", ExpectedType::Blob, nullptr, false, true, LegacyColumnKind::EmptyBlob },
		{ "mimeType", ExpectedType::Text, nullptr, false, true, LegacyColumnKind::EmptyText },
	};
	return specs;
}

[[nodiscard]] const KnownColumnSpec *FindColumnSpec(std::string_view name) {
	for (const auto &spec : MessageColumnSpecs()) {
		if (name == spec.name) {
			return &spec;
		}
	}
	return nullptr;
}

void ValidateAndUpgradeMessageTable(
		sqlite3 *db,
		const std::string &table,
		bool rewriteLegacy) {
	try {
		const auto existing = InspectTableColumns(db, table);
		if (existing.empty()) {
			return;
		}

		auto present = std::set<std::string>();
		auto hasLegacy = false;
		for (const auto &col : existing) {
			const auto *spec = FindColumnSpec(col.name);
			if (!spec) {
				throw std::runtime_error(
					"Unknown " + table + " column '" + col.name + "'; refusing data loss.");
			}
			if (!TypeMatchesExpected(col.type, spec->expectedType)) {
				throw std::runtime_error(
					"Incompatible type for " + table + "." + col.name + ": " + col.type);
			}
			hasLegacy |= spec->legacy;
			present.insert(col.name);
		}

		for (const auto &spec : MessageColumnSpecs()) {
			if (spec.required && !present.contains(spec.name)) {
				throw std::runtime_error(
					"Missing required " + table + " column '" + spec.name + "'.");
			}
		}

		if (rewriteLegacy && hasLegacy) {
			LOG(("Database: rewriting %1 to the compact shape without dropping rows.")
				.arg(QString::fromStdString(table)));
			const auto quotedTable = QuoteIdentifier(table);
			const auto rewritten = table + "_luxury_new";
			const auto quotedRewritten = QuoteIdentifier(rewritten);
			auto definitions = std::string();
			auto columns = std::string();
			auto values = std::string();
			for (const auto &spec : MessageColumnSpecs()) {
				if (spec.legacy) {
					continue;
				}
				if (!columns.empty()) {
					definitions += ", ";
					columns += ", ";
					values += ", ";
				}
				const auto quotedCol = QuoteIdentifier(spec.name);
				definitions += quotedCol + ' ' + spec.definition;
				columns += quotedCol;
				if (present.contains(spec.name)) {
					values += quotedTable + '.' + quotedCol;
				} else if (std::string_view(spec.name) == "postAuthor") {
					values += "''";
				} else if (std::string_view(spec.name) == "packed") {
					values += "x''";
				} else {
					throw std::runtime_error("Missing column without fallback.");
				}
			}

			Transaction tx(db);
			ExecSql(db, "CREATE TABLE " + quotedRewritten + " (" + definitions + ")");
			ExecSql(db, "INSERT INTO " + quotedRewritten + " (" + columns + ") SELECT " + values + " FROM " + quotedTable);
			ExecSql(db,
				"UPDATE sqlite_sequence SET seq = max(seq, coalesce("
				"(SELECT seq FROM sqlite_sequence WHERE name = '" + table + "'), 0)) "
				"WHERE name = '" + rewritten + "'");
			ExecSql(db, "DROP TABLE " + quotedTable);
			ExecSql(db, "ALTER TABLE " + quotedRewritten + " RENAME TO " + quotedTable);
			tx.commit();
			LOG(("Database: %1 rewritten, rows kept.").arg(QString::fromStdString(table)));
			return;
		}

		const auto quotedTable = QuoteIdentifier(table);
		if (!present.contains("postAuthor")) {
			ExecSql(db, "ALTER TABLE " + quotedTable + " ADD COLUMN \"postAuthor\" TEXT NOT NULL DEFAULT ''");
		}
		if (!present.contains("packed")) {
			ExecSql(db, "ALTER TABLE " + quotedTable + " ADD COLUMN \"packed\" BLOB NOT NULL DEFAULT x''");
		}
	} catch (const std::exception &ex) {
		LOG(("Database: failed to converge %1: %2")
			.arg(QString::fromStdString(table))
			.arg(QString::fromUtf8(ex.what())));
		ConvergeFailed = true;
		throw;
	}
}

void ConvergeMessageTables(sqlite3 *db) {
	// DeletedMessage can reach tens of millions of rows on disk, so never
	// rewrite it on startup; only add missing defaulted columns in O(1).
	// EditedMessage is small enough to strip legacy AyuGram columns cleanly.
	ValidateAndUpgradeMessageTable(db, "DeletedMessage", false);
	ValidateAndUpgradeMessageTable(db, "EditedMessage", true);
}

void BuildInsertDeletedSqlLocked(sqlite3 *db) {
	const auto cols = InspectTableColumns(db, "DeletedMessage");
	auto names = std::string(
		"\"userId\", \"dialogId\", \"groupedId\", \"peerId\", \"fromId\", "
		"\"topicId\", \"messageId\", \"date\", \"flags\", \"editDate\", \"views\", "
		"\"postAuthor\", \"entityCreateDate\", \"text\", \"textEntities\", \"packed\"");
	auto values = std::string(
		"?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16");

	for (const auto &col : cols) {
		const auto *spec = FindColumnSpec(col.name);
		if (!spec || !spec->legacy || !col.notNull || col.hasDefault) {
			continue;
		}
		names += ", " + QuoteIdentifier(col.name);
		switch (spec->legacyKind) {
		case LegacyColumnKind::IntZero:
			values += ", 0";
			break;
		case LegacyColumnKind::EmptyText:
			values += ", ''";
			break;
		case LegacyColumnKind::EmptyBlob:
			values += ", x''";
			break;
		}
	}
	InsertDeletedSql = "INSERT INTO DeletedMessage (" + names + ") VALUES (" + values + ")";
	InsertDeletedStmt.reset();
}

void EnsureBaseSchema(sqlite3 *db) {
	ExecSql(db,
		"CREATE TABLE IF NOT EXISTS SchemaVersion ("
		"id INTEGER PRIMARY KEY NOT NULL, "
		"version INTEGER NOT NULL);"
		"CREATE TABLE IF NOT EXISTS LuxuryMeta ("
		"key TEXT PRIMARY KEY NOT NULL, "
		"value TEXT NOT NULL) WITHOUT ROWID;"
		"CREATE TABLE IF NOT EXISTS DialogMessageCounts ("
		"userId INTEGER NOT NULL, "
		"dialogId INTEGER NOT NULL, "
		"deletedCount INTEGER NOT NULL DEFAULT 0, "
		"editedCount INTEGER NOT NULL DEFAULT 0, "
		"PRIMARY KEY (userId, dialogId)) WITHOUT ROWID;"
		"CREATE TABLE IF NOT EXISTS DeletedMessage ("
		"fakeId INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, "
		"userId INTEGER NOT NULL, dialogId INTEGER NOT NULL, groupedId INTEGER NOT NULL, "
		"peerId INTEGER NOT NULL, fromId INTEGER NOT NULL, topicId INTEGER NOT NULL, "
		"messageId INTEGER NOT NULL, date INTEGER NOT NULL, flags INTEGER NOT NULL, "
		"editDate INTEGER NOT NULL, views INTEGER NOT NULL, "
		"postAuthor TEXT NOT NULL DEFAULT '', entityCreateDate INTEGER NOT NULL, "
		"text TEXT NOT NULL, textEntities BLOB NOT NULL, "
		"packed BLOB NOT NULL DEFAULT x'');"
		"CREATE TABLE IF NOT EXISTS EditedMessage ("
		"fakeId INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, "
		"userId INTEGER NOT NULL, dialogId INTEGER NOT NULL, groupedId INTEGER NOT NULL, "
		"peerId INTEGER NOT NULL, fromId INTEGER NOT NULL, topicId INTEGER NOT NULL, "
		"messageId INTEGER NOT NULL, date INTEGER NOT NULL, flags INTEGER NOT NULL, "
		"editDate INTEGER NOT NULL, views INTEGER NOT NULL, "
		"postAuthor TEXT NOT NULL DEFAULT '', entityCreateDate INTEGER NOT NULL, "
		"text TEXT NOT NULL, textEntities BLOB NOT NULL, "
		"packed BLOB NOT NULL DEFAULT x'');"
		"CREATE TABLE IF NOT EXISTS RegexFilter ("
		"id BLOB PRIMARY KEY NOT NULL, "
		"text TEXT NOT NULL, enabled INTEGER NOT NULL, reversed INTEGER NOT NULL, "
		"caseInsensitive INTEGER NOT NULL, dialogId INTEGER);"
		"CREATE TABLE IF NOT EXISTS RegexFilterGlobalExclusion ("
		"fakeId INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, "
		"dialogId INTEGER NOT NULL, filterId BLOB NOT NULL);"
		"CREATE TABLE IF NOT EXISTS OnlineEvent ("
		"fakeId INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, "
		"userId INTEGER NOT NULL, dialogId INTEGER NOT NULL, peerId INTEGER NOT NULL, "
		"online INTEGER NOT NULL, at INTEGER NOT NULL);"
		"CREATE TABLE IF NOT EXISTS WatchEvent ("
		"fakeId INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, "
		"userId INTEGER NOT NULL, dialogId INTEGER NOT NULL, peerId INTEGER NOT NULL, "
		"otherPeerId INTEGER NOT NULL, kind INTEGER NOT NULL, messageId INTEGER NOT NULL, "
		"at INTEGER NOT NULL, title TEXT NOT NULL, extra TEXT NOT NULL);"
		"CREATE VIRTUAL TABLE IF NOT EXISTS DeletedMessageFts USING fts5("
		"body, tokenize='trigram case_sensitive 0', detail=none, content='', contentless_delete=1);");
}

void EnsureOptimalIndexes(sqlite3 *db) {
	ExecSql(db,
		"CREATE INDEX IF NOT EXISTS idx_deleted_dialog_msgid "
		"ON DeletedMessage(userId, dialogId, messageId DESC);"
		"CREATE INDEX IF NOT EXISTS idx_deleted_topic_msgid "
		"ON DeletedMessage(userId, dialogId, topicId, messageId DESC);"
		"CREATE INDEX IF NOT EXISTS idx_deleted_dialog_fakeid "
		"ON DeletedMessage(userId, dialogId, fakeId DESC);"
		"CREATE INDEX IF NOT EXISTS idx_edited_msg_fakeid "
		"ON EditedMessage(userId, dialogId, messageId, fakeId DESC);"
		"CREATE INDEX IF NOT EXISTS idx_edited_dialog_fakeid "
		"ON EditedMessage(userId, dialogId, fakeId DESC);"
		"CREATE INDEX IF NOT EXISTS idx_online_event_userId_dialogId_fakeId "
		"ON OnlineEvent(userId, dialogId, fakeId DESC);"
		"CREATE INDEX IF NOT EXISTS idx_watch_event_userId_dialogId_fakeId "
		"ON WatchEvent(userId, dialogId, fakeId DESC);"
		"CREATE INDEX IF NOT EXISTS idx_watch_event_userId_dialogId_at_fakeId "
		"ON WatchEvent(userId, dialogId, at DESC, fakeId DESC);"
		"CREATE INDEX IF NOT EXISTS idx_watch_event_dedup "
		"ON WatchEvent(userId, dialogId, kind, messageId);"
		"CREATE INDEX IF NOT EXISTS idx_regex_filter_dialogId "
		"ON RegexFilter(dialogId);"
		"CREATE INDEX IF NOT EXISTS idx_regex_excl_dialogId "
		"ON RegexFilterGlobalExclusion(dialogId, filterId);"
		"CREATE INDEX IF NOT EXISTS idx_regex_excl_filterId "
		"ON RegexFilterGlobalExclusion(filterId);");
}

void SetMetaLocked(sqlite3 *db, std::string_view key, std::string_view value) {
	auto *stmt = WriteStmts.get(db, WriteStmt::SetMeta, WriteSql(WriteStmt::SetMeta));
	ScopedReset reset(stmt);
	BindText(stmt, 1, key);
	BindText(stmt, 2, value);
	StepExpectDone(db, stmt);
}

[[nodiscard]] std::optional<std::string> GetMetaLocked(
		sqlite3 *db,
		std::string_view key) {
	const auto stmt = PrepareStmt(db, "SELECT value FROM LuxuryMeta WHERE key = ?1");
	BindText(stmt.get(), 1, key);
	if (sqlite3_step(stmt.get()) == SQLITE_ROW) {
		return ReadText(stmt.get(), 0);
	}
	return std::nullopt;
}

[[nodiscard]] bool TableHasRowsLocked(sqlite3 *db, const char *sql) {
	const auto stmt = PrepareStmt(db, sql);
	return sqlite3_step(stmt.get()) == SQLITE_ROW;
}

[[nodiscard]] ID QueryMaxIdLocked(sqlite3 *db, const char *sql) {
	const auto stmt = PrepareStmt(db, sql);
	if (sqlite3_step(stmt.get()) == SQLITE_ROW) {
		return sqlite3_column_int64(stmt.get(), 0);
	}
	return 0;
}

void RefreshFilterFlagsLocked(sqlite3 *db) {
	const auto anyFilter = TableHasRowsLocked(db, ReadSql(ReadStmt::HasAnyFilter));
	const auto perDialog = anyFilter && (
		TableHasRowsLocked(db, ReadSql(ReadStmt::HasScopedFilter))
		|| TableHasRowsLocked(db, ReadSql(ReadStmt::HasAnyExclusion)));
	// Even if RegexFilter is empty, an orphan exclusion table still counts.
	const auto anyPerDialog = perDialog
		|| (!anyFilter && TableHasRowsLocked(db, ReadSql(ReadStmt::HasAnyExclusion)));
	CachedHasFilters.store(anyFilter, std::memory_order_release);
	CachedHasPerDialogFilters.store(anyPerDialog, std::memory_order_release);
	FilterFlagsKnown.store(true, std::memory_order_release);
}

constexpr auto kFtsFormatVersion = "pua4_none_v1";

void RunMigrations(sqlite3 *db, bool freshDatabase) {
	if (freshDatabase) {
		Transaction tx(db);
		EnsureOptimalIndexes(db);
		ExecSql(db, "INSERT OR REPLACE INTO SchemaVersion (id, version) VALUES (1, "
			+ std::to_string(kLatestSchemaVersion) + ")");
		SetMetaLocked(db, "fts_format", kFtsFormatVersion);
		SetMetaLocked(db, "fts_backfill_done", "1");
		SetMetaLocked(db, "fts_backfill_next_id", "0");
		SetMetaLocked(db, "counts_seeded_all", "1");
		tx.commit();
		FtsReady.store(true, std::memory_order_release);
		CountsSeededAll.store(true, std::memory_order_release);
		FtsBackfillNextId = 0;
		return;
	}

	int currentVersion = 0;
	{
		const auto stmt = PrepareStmt(db, "SELECT version FROM SchemaVersion WHERE id = 1");
		if (sqlite3_step(stmt.get()) == SQLITE_ROW) {
			currentVersion = sqlite3_column_int(stmt.get(), 0);
		} else {
			LOG(("No SchemaVersion, assuming 0"));
			ExecSql(db, "INSERT OR IGNORE INTO SchemaVersion (id, version) VALUES (1, 0)");
		}
	}

	if (currentVersion < kLatestSchemaVersion) {
		LOG(("Database version: %1. Latest version: %2.")
			.arg(currentVersion)
			.arg(kLatestSchemaVersion));
		for (int v = currentVersion + 1; v <= kLatestSchemaVersion; ++v) {
			LOG(("Migration for version: %1").arg(v));
			Transaction tx(db);
			if (v == 1) {
				ExecSql(db, "DROP TABLE IF EXISTS RegexFilter");
				ExecSql(db,
					"CREATE TABLE IF NOT EXISTS RegexFilter ("
					"id BLOB PRIMARY KEY NOT NULL, "
					"text TEXT NOT NULL, enabled INTEGER NOT NULL, reversed INTEGER NOT NULL, "
					"caseInsensitive INTEGER NOT NULL, dialogId INTEGER)");
			} else if (v == 2) {
				ExecSql(db,
					"DROP TABLE IF EXISTS DeletedDialog;"
					"DROP TABLE IF EXISTS SpyMessageRead;"
					"DROP TABLE IF EXISTS SpyMessageContentsRead;");
			} else if (v == 3) {
				// Replaced by idx_deleted_dialog_msgid and idx_deleted_topic_msgid.
				ExecSql(db,
					"DROP INDEX IF EXISTS idx_deleted_message_userId_dialogId_topicId_messageId;"
					"DROP INDEX IF EXISTS idx_edited_message_userId_dialogId_messageId;");
				EnsureOptimalIndexes(db);
			}
			ExecSql(db, "UPDATE SchemaVersion SET version = " + std::to_string(v) + " WHERE id = 1");
			tx.commit();
			LOG(("Applied migration for version: %1.").arg(v));
		}
	} else {
		EnsureOptimalIndexes(db);
	}

	const auto countsMeta = GetMetaLocked(db, "counts_seeded_all");
	if (countsMeta.has_value()) {
		CountsSeededAll.store(*countsMeta == "1", std::memory_order_release);
	} else {
		const auto emptyTables =
			!TableHasRowsLocked(db, "SELECT 1 FROM DeletedMessage LIMIT 1")
			&& !TableHasRowsLocked(db, "SELECT 1 FROM EditedMessage LIMIT 1");
		SetMetaLocked(db, "counts_seeded_all", emptyTables ? "1" : "0");
		CountsSeededAll.store(emptyTables, std::memory_order_release);
	}

	const auto ftsFormatMeta = GetMetaLocked(db, "fts_format");
	if (!ftsFormatMeta.has_value() || *ftsFormatMeta != kFtsFormatVersion) {
		Transaction tx(db);
		ExecSql(db,
			"DROP TABLE IF EXISTS DeletedMessageFts;"
			"CREATE VIRTUAL TABLE DeletedMessageFts USING fts5("
			"body, tokenize='trigram case_sensitive 0', detail=none, content='', contentless_delete=1);");
		SetMetaLocked(db, "fts_format", kFtsFormatVersion);
		const auto maxId = QueryMaxIdLocked(db, "SELECT COALESCE(MAX(fakeId), 0) FROM DeletedMessage");
		if (maxId <= 0) {
			SetMetaLocked(db, "fts_backfill_done", "1");
			SetMetaLocked(db, "fts_backfill_next_id", "0");
			FtsReady.store(true, std::memory_order_release);
			FtsBackfillNextId = 0;
		} else {
			FtsBackfillNextId = maxId + 1;
			SetMetaLocked(db, "fts_backfill_done", "0");
			SetMetaLocked(db, "fts_backfill_next_id", std::to_string(FtsBackfillNextId));
			FtsReady.store(false, std::memory_order_release);
		}
		tx.commit();
		return;
	}

	const auto ftsDoneMeta = GetMetaLocked(db, "fts_backfill_done");
	const auto ftsNextMeta = GetMetaLocked(db, "fts_backfill_next_id");
	if (ftsDoneMeta.has_value() && *ftsDoneMeta == "1") {
		FtsReady.store(true, std::memory_order_release);
		FtsBackfillNextId = 0;
	} else {
		std::optional<ID> parsedNext;
		if (ftsNextMeta.has_value() && !ftsNextMeta->empty()) {
			ID val = 0;
			const auto *begin = ftsNextMeta->data();
			const auto *end = begin + ftsNextMeta->size();
			const auto [ptr, ec] = std::from_chars(begin, end, val);
			if (ec == std::errc() && ptr == end && val >= 0) {
				parsedNext = val;
			}
		}
		if (parsedNext.has_value()) {
			FtsBackfillNextId = *parsedNext;
			const auto done = (FtsBackfillNextId <= 1);
			if (done) {
				SetMetaLocked(db, "fts_backfill_done", "1");
			}
			FtsReady.store(done, std::memory_order_release);
		} else {
			const auto maxId = QueryMaxIdLocked(db, "SELECT COALESCE(MAX(fakeId), 0) FROM DeletedMessage");
			if (maxId <= 0) {
				SetMetaLocked(db, "fts_backfill_done", "1");
				SetMetaLocked(db, "fts_backfill_next_id", "0");
				FtsReady.store(true, std::memory_order_release);
				FtsBackfillNextId = 0;
			} else {
				FtsBackfillNextId = maxId + 1;
				SetMetaLocked(db, "fts_backfill_done", "0");
				SetMetaLocked(db, "fts_backfill_next_id", std::to_string(FtsBackfillNextId));
				FtsReady.store(false, std::memory_order_release);
			}
		}
	}
}

bool SeedDialogCountsIfMissingLocked(sqlite3 *db, ID userId, ID dialogId) {
	if (CountsSeededAll.load(std::memory_order_acquire)) {
		return false;
	}
	auto *checkStmt = WriteStmts.get(
		db,
		WriteStmt::HasDialogCounts,
		WriteSql(WriteStmt::HasDialogCounts));
	{
		ScopedReset reset(checkStmt);
		sqlite3_bind_int64(checkStmt, 1, userId);
		sqlite3_bind_int64(checkStmt, 2, dialogId);
		if (sqlite3_step(checkStmt) == SQLITE_ROW) {
			return false;
		}
	}
	auto *seedStmt = WriteStmts.get(
		db,
		WriteStmt::SeedDialogCounts,
		WriteSql(WriteStmt::SeedDialogCounts));
	ScopedReset reset(seedStmt);
	sqlite3_bind_int64(seedStmt, 1, userId);
	sqlite3_bind_int64(seedStmt, 2, dialogId);
	StepExpectDone(db, seedStmt);
	return true;
}

void ScheduleFtsBackfillStep();

void RunFtsBackfillStep() {
	if (ShuttingDown.load(std::memory_order_acquire)
		|| !Ready.load(std::memory_order_acquire)
		|| FtsReady.load(std::memory_order_acquire)) {
		return;
	}

	auto moreRemaining = false;
	{
		const auto lock = std::lock_guard(WriteMutex);
		BackfillScheduled = false;
		if (!WriteDb
			|| ShuttingDown.load(std::memory_order_acquire)
			|| FtsReady.load(std::memory_order_acquire)) {
			return;
		}

		try {
			struct PendingFtsRow final {
				ID fakeId = 0;
				ID userId = 0;
				ID dialogId = 0;
				std::string text;
			};
			auto batch = std::vector<PendingFtsRow>();
			batch.reserve(kFtsBackfillBatchSize);

			auto *selectStmt = WriteStmts.get(
				WriteDb,
				WriteStmt::SelectBackfillBatch,
				WriteSql(WriteStmt::SelectBackfillBatch));
			{
				ScopedReset reset(selectStmt);
				sqlite3_bind_int64(selectStmt, 1, FtsBackfillNextId);
				sqlite3_bind_int(selectStmt, 2, kFtsBackfillBatchSize);
				while (sqlite3_step(selectStmt) == SQLITE_ROW) {
					PendingFtsRow row;
					row.fakeId = sqlite3_column_int64(selectStmt, 0);
					row.userId = sqlite3_column_int64(selectStmt, 1);
					row.dialogId = sqlite3_column_int64(selectStmt, 2);
					const auto packedBytes = sqlite3_column_bytes(selectStmt, 4);
					if (packedBytes > 0) {
						const auto *packedPtr = reinterpret_cast<const std::uint8_t*>(
							sqlite3_column_blob(selectStmt, 4));
						if (!UnpackTextOnly(packedPtr, packedBytes, row.text)) {
							row.text.clear();
						}
					} else {
						row.text = ReadText(selectStmt, 3);
					}
					batch.push_back(std::move(row));
				}
			}

			Transaction tx(WriteDb);
			if (batch.empty()) {
				FtsBackfillNextId = 0;
				SetMetaLocked(WriteDb, "fts_backfill_next_id", "0");
				SetMetaLocked(WriteDb, "fts_backfill_done", "1");
				tx.commit();
				FtsReady.store(true, std::memory_order_release);
				return;
			}

			auto *ftsStmt = WriteStmts.get(
				WriteDb,
				WriteStmt::InsertDeletedFts,
				WriteSql(WriteStmt::InsertDeletedFts));
			for (const auto &row : batch) {
				if (!row.text.empty()) {
					const auto ftsBody = FormatFtsBody(row.userId, row.dialogId, row.text);
					ScopedReset reset(ftsStmt);
					sqlite3_bind_int64(ftsStmt, 1, row.fakeId);
					BindText(ftsStmt, 2, ftsBody);
					StepExpectDone(WriteDb, ftsStmt);
				}
			}

			FtsBackfillNextId = batch.back().fakeId;
			if (FtsBackfillNextId <= 1
				|| static_cast<int>(batch.size()) < kFtsBackfillBatchSize) {
				FtsBackfillNextId = 0;
				SetMetaLocked(WriteDb, "fts_backfill_next_id", "0");
				SetMetaLocked(WriteDb, "fts_backfill_done", "1");
				tx.commit();
				FtsReady.store(true, std::memory_order_release);
				return;
			}
			SetMetaLocked(
				WriteDb,
				"fts_backfill_next_id",
				std::to_string(FtsBackfillNextId));
			tx.commit();
			moreRemaining = !ShuttingDown.load(std::memory_order_acquire);
		} catch (const std::exception &ex) {
			LOG(("Database FTS backfill failed: %1").arg(ex.what()));
			return;
		}
	}

	if (moreRemaining) {
		ScheduleFtsBackfillStep();
	}
}

void ScheduleFtsBackfillStep() {
	if (ShuttingDown.load(std::memory_order_acquire)
		|| FtsReady.load(std::memory_order_acquire)) {
		return;
	}
	{
		const auto lock = std::lock_guard(WriteMutex);
		if (BackfillScheduled || FtsReady.load(std::memory_order_acquire)) {
			return;
		}
		BackfillScheduled = true;
	}
	LuxuryDatabase::async([] {
		RunFtsBackfillStep();
	});
}

void OpenAndConfigureWriterLocked() {
	sqlite3 *raw = nullptr;
	const auto rc = sqlite3_open_v2(
		kDatabasePath,
		&raw,
		SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE,
		nullptr);
	if (rc != SQLITE_OK) {
		auto msg = raw ? std::string(sqlite3_errmsg(raw)) : std::string("sqlite3_open_v2 failed");
		if (raw) {
			sqlite3_close(raw);
		}
		throw std::runtime_error(msg);
	}
	WriteDb = raw;
	ConfigureConnection(WriteDb);
	ExecSql(WriteDb,
		"PRAGMA journal_mode = WAL;"
		"PRAGMA synchronous = NORMAL;"
		"PRAGMA cache_size = -65536;"
		"PRAGMA mmap_size = 268435456;"
		"PRAGMA temp_store = MEMORY;"
		"PRAGMA journal_size_limit = 67108864;"
		"PRAGMA wal_autocheckpoint = 1000;");
}

[[nodiscard]] sqlite3_stmt *PrepareReadMessageWindowStmt(
		ReaderGuard &reader,
		bool byTopic,
		bool hasMin,
		bool hasMax) {
	if (!byTopic) {
		if (!hasMin && !hasMax) return reader.stmt(ReadStmt::DeletedAnyTopicNone);
		if (hasMin && !hasMax) return reader.stmt(ReadStmt::DeletedAnyTopicMin);
		if (!hasMin && hasMax) return reader.stmt(ReadStmt::DeletedAnyTopicMax);
		return reader.stmt(ReadStmt::DeletedAnyTopicBoth);
	}
	if (!hasMin && !hasMax) return reader.stmt(ReadStmt::DeletedByTopicNone);
	if (hasMin && !hasMax) return reader.stmt(ReadStmt::DeletedByTopicMin);
	if (!hasMin && hasMax) return reader.stmt(ReadStmt::DeletedByTopicMax);
	return reader.stmt(ReadStmt::DeletedByTopicBoth);
}

void BindReadMessageWindowStmt(
		sqlite3_stmt *stmt,
		ID userId,
		ID dialogId,
		ID topicId,
		bool hasMin,
		ID minId,
		bool hasMax,
		ID maxId,
		int limit) {
	int idx = 1;
	sqlite3_bind_int64(stmt, idx++, userId);
	sqlite3_bind_int64(stmt, idx++, dialogId);
	if (topicId != 0) {
		sqlite3_bind_int64(stmt, idx++, topicId);
	}
	if (hasMin) {
		sqlite3_bind_int64(stmt, idx++, minId);
	}
	if (hasMax) {
		sqlite3_bind_int64(stmt, idx++, maxId);
	}
	sqlite3_bind_int(stmt, idx, limit);
}

template <typename PrepareAndBindFn>
[[nodiscard]] std::vector<DeletedMessage> RunCursorSearch(
		ID maxId,
		int totalLimit,
		int initialBatchSize,
		const SearchMatcher &matcher,
		PrepareAndBindFn &&prepareAndBind) {
	struct Candidate final {
		DeletedMessage row;
		bool matched = false;
	};
	auto results = std::vector<DeletedMessage>();
	results.reserve(static_cast<std::size_t>(std::min(totalLimit, 128)));

	auto hasUpper = (maxId != 0);
	auto upperBound = maxId;
	auto batchSize = initialBatchSize;
	auto scratchText = std::string();

	while (static_cast<int>(results.size()) < totalLimit) {
		auto *stmt = prepareAndBind(hasUpper, upperBound, batchSize);
		ScopedReset reset(stmt);

		auto candidates = std::vector<Candidate>();
		candidates.reserve(static_cast<std::size_t>(batchSize));
		while (sqlite3_step(stmt) == SQLITE_ROW) {
			Candidate entry;
			entry.matched = RowMatchesSearch(stmt, matcher, scratchText);
			if (entry.matched) {
				ReadMessageBase(stmt, entry.row);
			} else {
				entry.row.messageId = sqlite3_column_int64(stmt, 7);
			}
			candidates.push_back(std::move(entry));
		}

		const auto rawCount = static_cast<int>(candidates.size());
		if (rawCount == 0) {
			break;
		}

		const auto minBatchMsgId = candidates.back().row.messageId;
		const auto fullBatch = (rawCount == batchSize);
		if (fullBatch && candidates.front().row.messageId == minBatchMsgId) {
			if (batchSize < 16384) {
				batchSize = std::min(batchSize * 2, 16384);
				continue;
			}
		}

		ID lastKeptMsgId = 0;
		bool keptAnyBoundary = false;
		for (auto &entry : candidates) {
			if (fullBatch
				&& candidates.front().row.messageId != minBatchMsgId
				&& entry.row.messageId == minBatchMsgId) {
				break;
			}
			lastKeptMsgId = entry.row.messageId;
			keptAnyBoundary = true;
			if (entry.matched) {
				results.push_back(std::move(entry.row));
				if (static_cast<int>(results.size()) >= totalLimit) {
					return results;
				}
			}
		}

		if (!fullBatch || !keptAnyBoundary) {
			break;
		}
		hasUpper = true;
		upperBound = lastKeptMsgId;
	}

	return results;
}

[[nodiscard]] std::vector<DeletedMessage> SearchDeletedWithFts(
		ReaderGuard &reader,
		ID userId,
		ID dialogId,
		ID topicId,
		ID minId,
		ID maxId,
		int totalLimit,
		const std::string &ftsExpr,
		const SearchMatcher &matcher) {
	const auto hasMin = (minId != 0);
	return RunCursorSearch(
		maxId,
		totalLimit,
		std::clamp(totalLimit * 2, 64, 512),
		matcher,
		[&](bool hasUpper, ID upperBound, int batchSize) {
			auto *stmt = (topicId != 0)
				? reader.stmt(ReadStmt::DeletedFtsWithTopic)
				: reader.stmt(ReadStmt::DeletedFtsAnyTopic);
			int idx = 1;
			BindText(stmt, idx++, ftsExpr);
			sqlite3_bind_int64(stmt, idx++, userId);
			sqlite3_bind_int64(stmt, idx++, dialogId);
			if (topicId != 0) {
				sqlite3_bind_int64(stmt, idx++, topicId);
			}
			sqlite3_bind_int(stmt, idx++, hasMin ? 1 : 0);
			sqlite3_bind_int64(stmt, idx++, minId);
			sqlite3_bind_int(stmt, idx++, hasUpper ? 1 : 0);
			sqlite3_bind_int64(stmt, idx++, upperBound);
			sqlite3_bind_int(stmt, idx, batchSize);
			return stmt;
		});
}

[[nodiscard]] std::vector<DeletedMessage> SearchDeletedByIndexScan(
		ReaderGuard &reader,
		ID userId,
		ID dialogId,
		ID topicId,
		ID minId,
		ID maxId,
		int totalLimit,
		const SearchMatcher &matcher) {
	const auto byTopic = (topicId != 0);
	const auto hasMin = (minId != 0);
	return RunCursorSearch(
		maxId,
		totalLimit,
		512,
		matcher,
		[&](bool hasUpper, ID upperBound, int batchSize) {
			auto *stmt = PrepareReadMessageWindowStmt(reader, byTopic, hasMin, hasUpper);
			BindReadMessageWindowStmt(
				stmt,
				userId,
				dialogId,
				topicId,
				hasMin,
				minId,
				hasUpper,
				upperBound,
				batchSize);
			return stmt;
		});
}

} // namespace

namespace LuxuryDatabase {

void async(FnMut<void()> &&work) {
	DatabaseQueue.async([work = std::move(work)]() mutable {
		// crl::queue runs this as a pool task with no join point, so an exception
		// leaving here is std::terminate, not a caught failure.
		try {
			work();
		} catch (const std::exception &ex) {
			LOG(("Database task failed: %1").arg(ex.what()));
		} catch (...) {
			LOG(("Database task failed with an unknown exception."));
		}
	});
}

void shutdown() {
	ShuttingDown.store(true, std::memory_order_release);
	Ready.store(false, std::memory_order_release);
	DbEpoch.fetch_add(1, std::memory_order_acq_rel);

	// Drain posted tasks before closing database handles.
	DatabaseQueue.sync([] {});

	CloseAllReaders();
	{
		const auto lock = std::lock_guard(WriteMutex);
		CloseWriterLocked();
	}
	{
		const auto lock = std::lock_guard(PendingRevisionsMutex);
		PendingRevisions.clear();
	}
	FtsReady.store(false, std::memory_order_release);
	CountsSeededAll.store(false, std::memory_order_release);
	FilterFlagsKnown.store(false, std::memory_order_release);
	CachedHasFilters.store(false, std::memory_order_release);
	CachedHasPerDialogFilters.store(false, std::memory_order_release);
}

void initialize() {
	auto needFtsBackfill = false;
	{
		const auto lock = std::lock_guard(WriteMutex);
		ShuttingDown.store(false, std::memory_order_release);
		Ready.store(false, std::memory_order_release);
		DbEpoch.fetch_add(1, std::memory_order_acq_rel);
		CloseAllReaders();
		CloseWriterLocked();

		ConvergeFailed = false;
		const auto freshDatabase = !QFile::exists(u"./tdata/ayudata.db"_q);
		auto needRecovery = false;

		try {
			OpenAndConfigureWriterLocked();
			if (!freshDatabase) {
				ConvergeMessageTables(WriteDb);
			}
			EnsureBaseSchema(WriteDb);
			RunMigrations(WriteDb, freshDatabase);
			BuildInsertDeletedSqlLocked(WriteDb);
			RefreshFilterFlagsLocked(WriteDb);
			Ready.store(true, std::memory_order_release);
			needFtsBackfill = !FtsReady.load(std::memory_order_acquire);
		} catch (const std::exception &ex) {
			LOG(("Database initialization failed: %1").arg(ex.what()));
			needRecovery = true;
		}

		if (needRecovery && ConvergeFailed) {
			CloseWriterLocked();
			LOG(("Database: leaving the file alone after a failed converge. Saved "
				"messages are intact; restart once there is room to rewrite them."));
			return;
		} else if (needRecovery) {
			CloseWriterLocked();
			CloseAllReaders();
			if (!MoveCurrentDatabase()) {
				return;
			}
			try {
				OpenAndConfigureWriterLocked();
				EnsureBaseSchema(WriteDb);
				RunMigrations(WriteDb, true);
				BuildInsertDeletedSqlLocked(WriteDb);
				RefreshFilterFlagsLocked(WriteDb);
				Ready.store(true, std::memory_order_release);
			} catch (const std::exception &ex) {
				LOG(("Database recovery failed: %1").arg(ex.what()));
				CloseWriterLocked();
				return;
			}
		}
	}

	if (needFtsBackfill) {
		ScheduleFtsBackfillStep();
	}
}

void enqueueEditedMessage(EditedMessage message) {
	const auto key = RevisionKey{
		message.userId,
		message.dialogId,
		message.messageId,
	};
	{
		const auto lock = std::lock_guard(PendingRevisionsMutex);
		++PendingRevisions[key];
	}
	async([message = std::move(message), key]() mutable {
		const auto cleanup = gsl::finally([&] {
			const auto lock = std::lock_guard(PendingRevisionsMutex);
			if (const auto it = PendingRevisions.find(key)
				; it != PendingRevisions.end() && --it->second <= 0) {
				PendingRevisions.erase(it);
			}
		});
		addEditedMessage(message);
	});
}

void addEditedMessage(const EditedMessage &message) {
	const auto lock = std::lock_guard(WriteMutex);
	if (!WriteDb || !Ready.load(std::memory_order_acquire)) {
		return;
	}
	try {
		const auto packed = PackTextAndEntities(message.text, message.textEntities);
		Transaction tx(WriteDb);
		SeedDialogCountsIfMissingLocked(WriteDb, message.userId, message.dialogId);
		{
			auto *stmt = WriteStmts.get(
				WriteDb,
				WriteStmt::InsertEdited,
				WriteSql(WriteStmt::InsertEdited));
			ScopedReset reset(stmt);
			BindMessageInsert(stmt, message, packed);
			StepExpectDone(WriteDb, stmt);
		}
		{
			auto *countStmt = WriteStmts.get(
				WriteDb,
				WriteStmt::UpsertCountsAddEdited,
				WriteSql(WriteStmt::UpsertCountsAddEdited));
			ScopedReset reset(countStmt);
			sqlite3_bind_int64(countStmt, 1, message.userId);
			sqlite3_bind_int64(countStmt, 2, message.dialogId);
			sqlite3_bind_int(countStmt, 3, 1);
			StepExpectDone(WriteDb, countStmt);
		}
		tx.commit();
	} catch (const std::exception &ex) {
		LOG(("Failed to save edited message: %1").arg(ex.what()));
	}
}

std::vector<EditedMessage> getEditedMessages(
		ID userId,
		ID dialogId,
		ID messageId,
		ID minId,
		ID maxId,
		int totalLimit) {
	if (totalLimit <= 0) {
		return {};
	}
	ReaderGuard reader;
	if (!reader) {
		return {};
	}
	try {
		const auto hasMin = (minId != 0);
		const auto hasMax = (maxId != 0);
		const auto stmtId = (!hasMin && !hasMax)
			? ReadStmt::EditedByMsgNone
			: (hasMin && !hasMax)
			? ReadStmt::EditedByMsgMin
			: (!hasMin && hasMax)
			? ReadStmt::EditedByMsgMax
			: ReadStmt::EditedByMsgBoth;
		auto *stmt = reader.stmt(stmtId);
		ScopedReset reset(stmt);
		int idx = 1;
		sqlite3_bind_int64(stmt, idx++, userId);
		sqlite3_bind_int64(stmt, idx++, dialogId);
		sqlite3_bind_int64(stmt, idx++, messageId);
		if (hasMin) {
			sqlite3_bind_int64(stmt, idx++, minId);
		}
		if (hasMax) {
			sqlite3_bind_int64(stmt, idx++, maxId);
		}
		sqlite3_bind_int(stmt, idx, totalLimit);

		auto result = std::vector<EditedMessage>();
		result.reserve(static_cast<std::size_t>(std::min(totalLimit, 64)));
		while (sqlite3_step(stmt) == SQLITE_ROW) {
			EditedMessage row;
			ReadMessageBase(stmt, row);
			result.push_back(std::move(row));
		}
		return result;
	} catch (const std::exception &ex) {
		LOG(("Failed to load edited messages: %1").arg(ex.what()));
		return {};
	}
}

std::vector<EditedMessage> getEditedMessagesForDialog(
		ID userId,
		ID dialogId,
		int totalLimit) {
	if (totalLimit <= 0) {
		return {};
	}
	ReaderGuard reader;
	if (!reader) {
		return {};
	}
	try {
		auto *stmt = reader.stmt(ReadStmt::EditedByDialog);
		ScopedReset reset(stmt);
		sqlite3_bind_int64(stmt, 1, userId);
		sqlite3_bind_int64(stmt, 2, dialogId);
		sqlite3_bind_int(stmt, 3, totalLimit);

		auto result = std::vector<EditedMessage>();
		result.reserve(static_cast<std::size_t>(std::min(totalLimit, 200)));
		while (sqlite3_step(stmt) == SQLITE_ROW) {
			EditedMessage row;
			ReadMessageBase(stmt, row);
			result.push_back(std::move(row));
		}
		return result;
	} catch (const std::exception &ex) {
		LOG(("Failed to load edited messages: %1").arg(ex.what()));
		return {};
	}
}

int countEditedMessagesForDialog(ID userId, ID dialogId) {
	ReaderGuard reader;
	if (!reader) {
		return 0;
	}
	try {
		{
			auto *stmt = reader.stmt(ReadStmt::ReadCounts);
			ScopedReset reset(stmt);
			sqlite3_bind_int64(stmt, 1, userId);
			sqlite3_bind_int64(stmt, 2, dialogId);
			if (sqlite3_step(stmt) == SQLITE_ROW) {
				return sqlite3_column_int(stmt, 1);
			}
		}
		if (CountsSeededAll.load(std::memory_order_acquire)) {
			return 0;
		}
		auto *fallback = reader.stmt(ReadStmt::FallbackCountEdited);
		ScopedReset reset(fallback);
		sqlite3_bind_int64(fallback, 1, userId);
		sqlite3_bind_int64(fallback, 2, dialogId);
		const auto total = (sqlite3_step(fallback) == SQLITE_ROW)
			? sqlite3_column_int(fallback, 0)
			: 0;
		async([userId, dialogId] {
			const auto lock = std::lock_guard(WriteMutex);
			if (!WriteDb || !Ready.load(std::memory_order_acquire)) {
				return;
			}
			try {
				SeedDialogCountsIfMissingLocked(WriteDb, userId, dialogId);
			} catch (...) {
			}
		});
		return total;
	} catch (const std::exception &ex) {
		LOG(("Failed to count edited messages: %1").arg(ex.what()));
		return 0;
	}
}

bool hasRevisions(ID userId, ID dialogId, ID messageId) {
	{
		const auto lock = std::lock_guard(PendingRevisionsMutex);
		if (PendingRevisions.contains(RevisionKey{ userId, dialogId, messageId })) {
			return true;
		}
	}
	ReaderGuard reader;
	if (!reader) {
		return false;
	}
	try {
		auto *stmt = reader.stmt(ReadStmt::HasRevisions);
		ScopedReset reset(stmt);
		sqlite3_bind_int64(stmt, 1, userId);
		sqlite3_bind_int64(stmt, 2, dialogId);
		sqlite3_bind_int64(stmt, 3, messageId);
		return sqlite3_step(stmt) == SQLITE_ROW;
	} catch (const std::exception &ex) {
		LOG(("Failed to check if message has revisions: %1").arg(ex.what()));
		return false;
	}
}

void addDeletedMessage(DeletedMessage message) {
	auto messages = std::vector<DeletedMessage>();
	messages.push_back(std::move(message));
	addDeletedMessages(std::move(messages));
}

void addDeletedMessages(std::vector<DeletedMessage> &&messages) {
	if (messages.empty()) {
		return;
	}
	const auto lock = std::lock_guard(WriteMutex);
	if (!WriteDb || !Ready.load(std::memory_order_acquire)) {
		return;
	}
	try {
		if (!InsertDeletedStmt) {
			InsertDeletedStmt = PrepareStmt(WriteDb, InsertDeletedSql.c_str(), true);
		}
		auto *insertStmt = InsertDeletedStmt.get();
		auto *ftsStmt = WriteStmts.get(
			WriteDb,
			WriteStmt::InsertDeletedFts,
			WriteSql(WriteStmt::InsertDeletedFts));

		Transaction tx(WriteDb);
		auto addedByDialog = std::map<std::pair<ID, ID>, int>();
		for (const auto &message : messages) {
			++addedByDialog[{ message.userId, message.dialogId }];
		}
		for (const auto &[key, count] : addedByDialog) {
			SeedDialogCountsIfMissingLocked(WriteDb, key.first, key.second);
		}

		for (const auto &message : messages) {
			const auto packed = PackTextAndEntities(message.text, message.textEntities);
			{
				ScopedReset reset(insertStmt);
				BindMessageInsert(insertStmt, message, packed);
				StepExpectDone(WriteDb, insertStmt);
			}
			if (!message.text.empty()) {
				const auto fakeId = sqlite3_last_insert_rowid(WriteDb);
				const auto ftsBody = FormatFtsBody(message.userId, message.dialogId, message.text);
				ScopedReset ftsReset(ftsStmt);
				sqlite3_bind_int64(ftsStmt, 1, fakeId);
				BindText(ftsStmt, 2, ftsBody);
				StepExpectDone(WriteDb, ftsStmt);
			}
		}

		auto *countStmt = WriteStmts.get(
			WriteDb,
			WriteStmt::UpsertCountsAddDeleted,
			WriteSql(WriteStmt::UpsertCountsAddDeleted));
		for (const auto &[key, count] : addedByDialog) {
			ScopedReset reset(countStmt);
			sqlite3_bind_int64(countStmt, 1, key.first);
			sqlite3_bind_int64(countStmt, 2, key.second);
			sqlite3_bind_int(countStmt, 3, count);
			StepExpectDone(WriteDb, countStmt);
		}
		tx.commit();
	} catch (const std::exception &ex) {
		LOG(("Failed to save deleted message: %1").arg(ex.what()));
	}
}

std::vector<DeletedMessage> getDeletedMessages(
		ID userId,
		ID dialogId,
		ID topicId,
		ID minId,
		ID maxId,
		int totalLimit,
		const std::string &searchQuery) {
	if (totalLimit <= 0) {
		return {};
	}
	ReaderGuard reader;
	if (!reader) {
		return {};
	}
	try {
		if (searchQuery.empty()) {
			const auto byTopic = (topicId != 0);
			const auto hasMin = (minId != 0);
			const auto hasMax = (maxId != 0);
			auto *stmt = PrepareReadMessageWindowStmt(reader, byTopic, hasMin, hasMax);
			ScopedReset reset(stmt);
			BindReadMessageWindowStmt(
				stmt,
				userId,
				dialogId,
				topicId,
				hasMin,
				minId,
				hasMax,
				maxId,
				totalLimit);

			auto result = std::vector<DeletedMessage>();
			result.reserve(static_cast<std::size_t>(std::min(totalLimit, 64)));
			while (sqlite3_step(stmt) == SQLITE_ROW) {
				DeletedMessage row;
				ReadMessageBase(stmt, row);
				result.push_back(std::move(row));
			}
			return result;
		}

		const SearchMatcher matcher(searchQuery);
		const auto ftsExpr = FtsReady.load(std::memory_order_acquire)
			? BuildFtsMatchQuery(userId, dialogId, searchQuery)
			: std::optional<std::string>();
		if (ftsExpr.has_value()) {
			return SearchDeletedWithFts(
				reader,
				userId,
				dialogId,
				topicId,
				minId,
				maxId,
				totalLimit,
				*ftsExpr,
				matcher);
		}
		return SearchDeletedByIndexScan(
			reader,
			userId,
			dialogId,
			topicId,
			minId,
			maxId,
			totalLimit,
			matcher);
	} catch (const std::exception &ex) {
		LOG(("Failed to load deleted messages: %1").arg(ex.what()));
		return {};
	}
}

std::vector<DeletedMessage> getDeletedMessagesForDialog(
		ID userId,
		ID dialogId,
		int totalLimit) {
	if (totalLimit <= 0) {
		return {};
	}
	ReaderGuard reader;
	if (!reader) {
		return {};
	}
	try {
		auto *stmt = reader.stmt(ReadStmt::DeletedByDialog);
		ScopedReset reset(stmt);
		sqlite3_bind_int64(stmt, 1, userId);
		sqlite3_bind_int64(stmt, 2, dialogId);
		sqlite3_bind_int(stmt, 3, totalLimit);

		auto result = std::vector<DeletedMessage>();
		result.reserve(static_cast<std::size_t>(std::min(totalLimit, 200)));
		while (sqlite3_step(stmt) == SQLITE_ROW) {
			DeletedMessage row;
			ReadMessageBase(stmt, row);
			result.push_back(std::move(row));
		}
		return result;
	} catch (const std::exception &ex) {
		LOG(("Failed to load deleted messages: %1").arg(ex.what()));
		return {};
	}
}

int countDeletedMessages(ID userId, ID dialogId) {
	ReaderGuard reader;
	if (!reader) {
		return 0;
	}
	try {
		{
			auto *stmt = reader.stmt(ReadStmt::ReadCounts);
			ScopedReset reset(stmt);
			sqlite3_bind_int64(stmt, 1, userId);
			sqlite3_bind_int64(stmt, 2, dialogId);
			if (sqlite3_step(stmt) == SQLITE_ROW) {
				return sqlite3_column_int(stmt, 0);
			}
		}
		if (CountsSeededAll.load(std::memory_order_acquire)) {
			return 0;
		}
		auto *fallback = reader.stmt(ReadStmt::FallbackCountDeleted);
		ScopedReset reset(fallback);
		sqlite3_bind_int64(fallback, 1, userId);
		sqlite3_bind_int64(fallback, 2, dialogId);
		const auto total = (sqlite3_step(fallback) == SQLITE_ROW)
			? sqlite3_column_int(fallback, 0)
			: 0;
		async([userId, dialogId] {
			const auto lock = std::lock_guard(WriteMutex);
			if (!WriteDb || !Ready.load(std::memory_order_acquire)) {
				return;
			}
			try {
				SeedDialogCountsIfMissingLocked(WriteDb, userId, dialogId);
			} catch (...) {
			}
		});
		return total;
	} catch (const std::exception &ex) {
		LOG(("Failed to count deleted messages: %1").arg(ex.what()));
		return 0;
	}
}

void removeDeletedMessage(ID userId, ID dialogId, ID messageId) {
	const auto lock = std::lock_guard(WriteMutex);
	if (!WriteDb || !Ready.load(std::memory_order_acquire)) {
		return;
	}
	try {
		Transaction tx(WriteDb);
		auto fakeIds = std::vector<ID>();
		{
			auto *selStmt = WriteStmts.get(
				WriteDb,
				WriteStmt::SelectDeletedFakeIdsByMsg,
				WriteSql(WriteStmt::SelectDeletedFakeIdsByMsg));
			ScopedReset reset(selStmt);
			sqlite3_bind_int64(selStmt, 1, userId);
			sqlite3_bind_int64(selStmt, 2, dialogId);
			sqlite3_bind_int64(selStmt, 3, messageId);
			while (sqlite3_step(selStmt) == SQLITE_ROW) {
				fakeIds.push_back(sqlite3_column_int64(selStmt, 0));
			}
		}
		if (!fakeIds.empty()) {
			auto *ftsDelStmt = WriteStmts.get(
				WriteDb,
				WriteStmt::DeleteDeletedFtsByRowid,
				WriteSql(WriteStmt::DeleteDeletedFtsByRowid));
			for (const auto fakeId : fakeIds) {
				ScopedReset reset(ftsDelStmt);
				sqlite3_bind_int64(ftsDelStmt, 1, fakeId);
				StepExpectDone(WriteDb, ftsDelStmt);
			}
			auto *delStmt = WriteStmts.get(
				WriteDb,
				WriteStmt::DeleteDeletedByMsg,
				WriteSql(WriteStmt::DeleteDeletedByMsg));
			ScopedReset reset(delStmt);
			sqlite3_bind_int64(delStmt, 1, userId);
			sqlite3_bind_int64(delStmt, 2, dialogId);
			sqlite3_bind_int64(delStmt, 3, messageId);
			StepExpectDone(WriteDb, delStmt);
			const auto removed = sqlite3_changes(WriteDb);
			if (removed > 0 && !SeedDialogCountsIfMissingLocked(WriteDb, userId, dialogId)) {
				auto *decStmt = WriteStmts.get(
					WriteDb,
					WriteStmt::DecrementDeletedCount,
					WriteSql(WriteStmt::DecrementDeletedCount));
				ScopedReset decReset(decStmt);
				sqlite3_bind_int64(decStmt, 1, userId);
				sqlite3_bind_int64(decStmt, 2, dialogId);
				sqlite3_bind_int(decStmt, 3, removed);
				StepExpectDone(WriteDb, decStmt);
			}
		}
		tx.commit();
	} catch (const std::exception &ex) {
		LOG(("Failed to remove deleted message: %1").arg(ex.what()));
	}
}

void clearDeletedMessages(ID userId, ID dialogId, ID topicId) {
	const auto lock = std::lock_guard(WriteMutex);
	if (!WriteDb || !Ready.load(std::memory_order_acquire)) {
		return;
	}
	try {
		Transaction tx(WriteDb);
		if (topicId == 0) {
			{
				auto *ftsStmt = WriteStmts.get(
					WriteDb,
					WriteStmt::DeleteDeletedFtsByDialog,
					WriteSql(WriteStmt::DeleteDeletedFtsByDialog));
				ScopedReset reset(ftsStmt);
				sqlite3_bind_int64(ftsStmt, 1, userId);
				sqlite3_bind_int64(ftsStmt, 2, dialogId);
				StepExpectDone(WriteDb, ftsStmt);
			}
			{
				auto *delStmt = WriteStmts.get(
					WriteDb,
					WriteStmt::DeleteDeletedByDialog,
					WriteSql(WriteStmt::DeleteDeletedByDialog));
				ScopedReset reset(delStmt);
				sqlite3_bind_int64(delStmt, 1, userId);
				sqlite3_bind_int64(delStmt, 2, dialogId);
				StepExpectDone(WriteDb, delStmt);
			}
			if (!SeedDialogCountsIfMissingLocked(WriteDb, userId, dialogId)) {
				auto *countStmt = WriteStmts.get(
					WriteDb,
					WriteStmt::ResetDeletedCount,
					WriteSql(WriteStmt::ResetDeletedCount));
				ScopedReset reset(countStmt);
				sqlite3_bind_int64(countStmt, 1, userId);
				sqlite3_bind_int64(countStmt, 2, dialogId);
				StepExpectDone(WriteDb, countStmt);
			}
		} else {
			{
				auto *ftsStmt = WriteStmts.get(
					WriteDb,
					WriteStmt::DeleteDeletedFtsByTopic,
					WriteSql(WriteStmt::DeleteDeletedFtsByTopic));
				ScopedReset reset(ftsStmt);
				sqlite3_bind_int64(ftsStmt, 1, userId);
				sqlite3_bind_int64(ftsStmt, 2, dialogId);
				sqlite3_bind_int64(ftsStmt, 3, topicId);
				StepExpectDone(WriteDb, ftsStmt);
			}
			auto removed = 0;
			{
				auto *delStmt = WriteStmts.get(
					WriteDb,
					WriteStmt::DeleteDeletedByTopic,
					WriteSql(WriteStmt::DeleteDeletedByTopic));
				ScopedReset reset(delStmt);
				sqlite3_bind_int64(delStmt, 1, userId);
				sqlite3_bind_int64(delStmt, 2, dialogId);
				sqlite3_bind_int64(delStmt, 3, topicId);
				StepExpectDone(WriteDb, delStmt);
				removed = sqlite3_changes(WriteDb);
			}
			if (removed > 0 && !SeedDialogCountsIfMissingLocked(WriteDb, userId, dialogId)) {
				auto *decStmt = WriteStmts.get(
					WriteDb,
					WriteStmt::DecrementDeletedCount,
					WriteSql(WriteStmt::DecrementDeletedCount));
				ScopedReset reset(decStmt);
				sqlite3_bind_int64(decStmt, 1, userId);
				sqlite3_bind_int64(decStmt, 2, dialogId);
				sqlite3_bind_int(decStmt, 3, removed);
				StepExpectDone(WriteDb, decStmt);
			}
		}
		tx.commit();
	} catch (const std::exception &ex) {
		LOG(("Failed to clear deleted messages: %1").arg(ex.what()));
	}
}

void addOnlineEvent(OnlineEvent event) {
	const auto lock = std::lock_guard(WriteMutex);
	if (!WriteDb || !Ready.load(std::memory_order_acquire)) {
		return;
	}
	try {
		Transaction tx(WriteDb);
		{
			auto *stmt = WriteStmts.get(
				WriteDb,
				WriteStmt::InsertOnline,
				WriteSql(WriteStmt::InsertOnline));
			ScopedReset reset(stmt);
			sqlite3_bind_int64(stmt, 1, event.userId);
			sqlite3_bind_int64(stmt, 2, event.dialogId);
			sqlite3_bind_int64(stmt, 3, event.peerId);
			sqlite3_bind_int(stmt, 4, event.online ? 1 : 0);
			sqlite3_bind_int(stmt, 5, event.at);
			StepExpectDone(WriteDb, stmt);
		}
		std::optional<ID> cutoff;
		{
			auto *selStmt = WriteStmts.get(
				WriteDb,
				WriteStmt::SelectOnlineCutoff,
				WriteSql(WriteStmt::SelectOnlineCutoff));
			ScopedReset reset(selStmt);
			sqlite3_bind_int64(selStmt, 1, event.userId);
			sqlite3_bind_int64(selStmt, 2, event.dialogId);
			sqlite3_bind_int(selStmt, 3, kMaxOnlineEventsPerPeer);
			if (sqlite3_step(selStmt) == SQLITE_ROW) {
				cutoff = sqlite3_column_int64(selStmt, 0);
			}
		}
		if (cutoff.has_value()) {
			auto *pruneStmt = WriteStmts.get(
				WriteDb,
				WriteStmt::PruneOnline,
				WriteSql(WriteStmt::PruneOnline));
			ScopedReset reset(pruneStmt);
			sqlite3_bind_int64(pruneStmt, 1, event.userId);
			sqlite3_bind_int64(pruneStmt, 2, event.dialogId);
			sqlite3_bind_int64(pruneStmt, 3, *cutoff);
			StepExpectDone(WriteDb, pruneStmt);
		}
		tx.commit();
	} catch (const std::exception &ex) {
		LOG(("Failed to save online event: %1").arg(ex.what()));
	}
}

std::vector<OnlineEvent> getOnlineEvents(ID userId, ID dialogId, int totalLimit) {
	if (totalLimit <= 0) {
		return {};
	}
	ReaderGuard reader;
	if (!reader) {
		return {};
	}
	try {
		auto *stmt = reader.stmt(ReadStmt::OnlineEvents);
		ScopedReset reset(stmt);
		sqlite3_bind_int64(stmt, 1, userId);
		sqlite3_bind_int64(stmt, 2, dialogId);
		sqlite3_bind_int(stmt, 3, totalLimit);

		auto result = std::vector<OnlineEvent>();
		result.reserve(static_cast<std::size_t>(std::min(totalLimit, 200)));
		while (sqlite3_step(stmt) == SQLITE_ROW) {
			OnlineEvent row;
			row.fakeId = sqlite3_column_int64(stmt, 0);
			row.userId = sqlite3_column_int64(stmt, 1);
			row.dialogId = sqlite3_column_int64(stmt, 2);
			row.peerId = sqlite3_column_int64(stmt, 3);
			row.online = sqlite3_column_int(stmt, 4) != 0;
			row.at = sqlite3_column_int(stmt, 5);
			result.push_back(row);
		}
		return result;
	} catch (const std::exception &ex) {
		LOG(("Failed to load online events: %1").arg(ex.what()));
		return {};
	}
}

void clearOnlineEvents(ID userId, ID dialogId) {
	const auto lock = std::lock_guard(WriteMutex);
	if (!WriteDb || !Ready.load(std::memory_order_acquire)) {
		return;
	}
	try {
		auto *stmt = WriteStmts.get(
			WriteDb,
			WriteStmt::DeleteOnlineByDialog,
			WriteSql(WriteStmt::DeleteOnlineByDialog));
		ScopedReset reset(stmt);
		sqlite3_bind_int64(stmt, 1, userId);
		sqlite3_bind_int64(stmt, 2, dialogId);
		StepExpectDone(WriteDb, stmt);
	} catch (const std::exception &ex) {
		LOG(("Failed to clear online events: %1").arg(ex.what()));
	}
}

void addWatchEvent(WatchEvent event) {
	const auto lock = std::lock_guard(WriteMutex);
	if (!WriteDb || !Ready.load(std::memory_order_acquire)) {
		return;
	}
	try {
		Transaction tx(WriteDb);
		{
			auto *stmt = WriteStmts.get(
				WriteDb,
				WriteStmt::InsertWatch,
				WriteSql(WriteStmt::InsertWatch));
			ScopedReset reset(stmt);
			sqlite3_bind_int64(stmt, 1, event.userId);
			sqlite3_bind_int64(stmt, 2, event.dialogId);
			sqlite3_bind_int64(stmt, 3, event.peerId);
			sqlite3_bind_int64(stmt, 4, event.otherPeerId);
			sqlite3_bind_int(stmt, 5, event.kind);
			sqlite3_bind_int64(stmt, 6, event.messageId);
			sqlite3_bind_int(stmt, 7, event.at);
			BindText(stmt, 8, event.title);
			BindText(stmt, 9, event.extra);
			StepExpectDone(WriteDb, stmt);
		}
		std::optional<ID> cutoff;
		{
			auto *selStmt = WriteStmts.get(
				WriteDb,
				WriteStmt::SelectWatchCutoff,
				WriteSql(WriteStmt::SelectWatchCutoff));
			ScopedReset reset(selStmt);
			sqlite3_bind_int64(selStmt, 1, event.userId);
			sqlite3_bind_int64(selStmt, 2, event.dialogId);
			sqlite3_bind_int(selStmt, 3, kMaxWatchEventsPerPeer);
			if (sqlite3_step(selStmt) == SQLITE_ROW) {
				cutoff = sqlite3_column_int64(selStmt, 0);
			}
		}
		if (cutoff.has_value()) {
			auto *pruneStmt = WriteStmts.get(
				WriteDb,
				WriteStmt::PruneWatch,
				WriteSql(WriteStmt::PruneWatch));
			ScopedReset reset(pruneStmt);
			sqlite3_bind_int64(pruneStmt, 1, event.userId);
			sqlite3_bind_int64(pruneStmt, 2, event.dialogId);
			sqlite3_bind_int64(pruneStmt, 3, *cutoff);
			StepExpectDone(WriteDb, pruneStmt);
		}
		tx.commit();
	} catch (const std::exception &ex) {
		LOG(("Failed to save watch event: %1").arg(ex.what()));
	}
}

bool hasWatchEvent(ID userId, ID dialogId, ID messageId, int kind) {
	ReaderGuard reader;
	if (!reader) {
		return false;
	}
	try {
		auto *stmt = reader.stmt(ReadStmt::HasWatchEvent);
		ScopedReset reset(stmt);
		sqlite3_bind_int64(stmt, 1, userId);
		sqlite3_bind_int64(stmt, 2, dialogId);
		sqlite3_bind_int(stmt, 3, kind);
		sqlite3_bind_int64(stmt, 4, messageId);
		return sqlite3_step(stmt) == SQLITE_ROW;
	} catch (const std::exception &ex) {
		LOG(("Failed to check watch event: %1").arg(ex.what()));
		return false;
	}
}

std::vector<WatchEvent> getWatchEvents(ID userId, ID dialogId, int totalLimit) {
	if (totalLimit <= 0) {
		return {};
	}
	ReaderGuard reader;
	if (!reader) {
		return {};
	}
	try {
		auto *stmt = reader.stmt(ReadStmt::WatchEvents);
		ScopedReset reset(stmt);
		sqlite3_bind_int64(stmt, 1, userId);
		sqlite3_bind_int64(stmt, 2, dialogId);
		sqlite3_bind_int(stmt, 3, totalLimit);

		auto result = std::vector<WatchEvent>();
		result.reserve(static_cast<std::size_t>(std::min(totalLimit, 200)));
		while (sqlite3_step(stmt) == SQLITE_ROW) {
			WatchEvent row;
			row.fakeId = sqlite3_column_int64(stmt, 0);
			row.userId = sqlite3_column_int64(stmt, 1);
			row.dialogId = sqlite3_column_int64(stmt, 2);
			row.peerId = sqlite3_column_int64(stmt, 3);
			row.otherPeerId = sqlite3_column_int64(stmt, 4);
			row.kind = sqlite3_column_int(stmt, 5);
			row.messageId = sqlite3_column_int64(stmt, 6);
			row.at = sqlite3_column_int(stmt, 7);
			row.title = ReadText(stmt, 8);
			row.extra = ReadText(stmt, 9);
			result.push_back(std::move(row));
		}
		return result;
	} catch (const std::exception &ex) {
		LOG(("Failed to load watch events: %1").arg(ex.what()));
		return {};
	}
}

void clearWatchEvents(ID userId, ID dialogId) {
	const auto lock = std::lock_guard(WriteMutex);
	if (!WriteDb || !Ready.load(std::memory_order_acquire)) {
		return;
	}
	try {
		auto *stmt = WriteStmts.get(
			WriteDb,
			WriteStmt::DeleteWatchByDialog,
			WriteSql(WriteStmt::DeleteWatchByDialog));
		ScopedReset reset(stmt);
		sqlite3_bind_int64(stmt, 1, userId);
		sqlite3_bind_int64(stmt, 2, dialogId);
		StepExpectDone(WriteDb, stmt);
	} catch (const std::exception &ex) {
		LOG(("Failed to clear watch events: %1").arg(ex.what()));
	}
}

std::vector<RegexFilter> getAllRegexFilters() {
	ReaderGuard reader;
	if (!reader) {
		return {};
	}
	try {
		auto *stmt = reader.stmt(ReadStmt::AllFilters);
		ScopedReset reset(stmt);
		auto result = std::vector<RegexFilter>();
		while (sqlite3_step(stmt) == SQLITE_ROW) {
			result.push_back(ReadRegexFilter(stmt));
		}
		return result;
	} catch (const std::exception &ex) {
		LOG(("Failed to get all: %1").arg(ex.what()));
		return {};
	}
}

std::vector<RegexFilterGlobalExclusion> getAllFiltersExclusions() {
	ReaderGuard reader;
	if (!reader) {
		return {};
	}
	try {
		auto *stmt = reader.stmt(ReadStmt::AllExclusions);
		ScopedReset reset(stmt);
		auto result = std::vector<RegexFilterGlobalExclusion>();
		while (sqlite3_step(stmt) == SQLITE_ROW) {
			RegexFilterGlobalExclusion row;
			row.fakeId = sqlite3_column_int64(stmt, 0);
			row.dialogId = sqlite3_column_int64(stmt, 1);
			row.filterId = ReadBlob(stmt, 2);
			result.push_back(std::move(row));
		}
		return result;
	} catch (const std::exception &ex) {
		LOG(("Failed to get all: %1").arg(ex.what()));
		return {};
	}
}

std::vector<RegexFilter> getExcludedByDialogId(ID dialogId) {
	ReaderGuard reader;
	if (!reader) {
		return {};
	}
	try {
		auto *stmt = reader.stmt(ReadStmt::ExcludedByDialog);
		ScopedReset reset(stmt);
		sqlite3_bind_int64(stmt, 1, dialogId);
		auto result = std::vector<RegexFilter>();
		while (sqlite3_step(stmt) == SQLITE_ROW) {
			result.push_back(ReadRegexFilter(stmt));
		}
		return result;
	} catch (const std::exception &ex) {
		LOG(("Failed to get excluded by dialog id: %1").arg(ex.what()));
		return {};
	}
}

std::vector<RegexFilter> getShared() {
	ReaderGuard reader;
	if (!reader) {
		return {};
	}
	try {
		auto *stmt = reader.stmt(ReadStmt::SharedFilters);
		ScopedReset reset(stmt);
		auto result = std::vector<RegexFilter>();
		while (sqlite3_step(stmt) == SQLITE_ROW) {
			result.push_back(ReadRegexFilter(stmt));
		}
		return result;
	} catch (const std::exception &ex) {
		LOG(("Failed to get shared filters: %1").arg(ex.what()));
		return {};
	}
}

std::vector<RegexFilter> getByDialogId(ID dialogId) {
	ReaderGuard reader;
	if (!reader) {
		return {};
	}
	try {
		auto *stmt = reader.stmt(ReadStmt::FiltersByDialog);
		ScopedReset reset(stmt);
		sqlite3_bind_int64(stmt, 1, dialogId);
		auto result = std::vector<RegexFilter>();
		while (sqlite3_step(stmt) == SQLITE_ROW) {
			result.push_back(ReadRegexFilter(stmt));
		}
		return result;
	} catch (const std::exception &ex) {
		LOG(("Failed to get filters by dialog id: %1").arg(ex.what()));
		return {};
	}
}

bool applyFilterChanges(
		const std::vector<RegexFilter> &newFilters,
		const std::vector<std::vector<char>> &removeFiltersById,
		const std::vector<RegexFilter> &filterOverrides,
		const std::vector<RegexFilterGlobalExclusion> &newExclusions,
		const std::vector<RegexFilterGlobalExclusion> &removeExclusions) {
	const auto lock = std::lock_guard(WriteMutex);
	if (!WriteDb || !Ready.load(std::memory_order_acquire)) {
		return false;
	}
	try {
		Transaction tx(WriteDb);
		if (!newFilters.empty()) {
			auto *stmt = WriteStmts.get(
				WriteDb,
				WriteStmt::ReplaceFilter,
				WriteSql(WriteStmt::ReplaceFilter));
			for (const auto &filter : newFilters) {
				ScopedReset reset(stmt);
				BindBlob(stmt, 1, filter.id);
				BindText(stmt, 2, filter.text);
				sqlite3_bind_int(stmt, 3, filter.enabled ? 1 : 0);
				sqlite3_bind_int(stmt, 4, filter.reversed ? 1 : 0);
				sqlite3_bind_int(stmt, 5, filter.caseInsensitive ? 1 : 0);
				BindOptionalDialogId(stmt, 6, filter.dialogId);
				StepExpectDone(WriteDb, stmt);
			}
		}
		if (!removeFiltersById.empty()) {
			auto *delExcl = WriteStmts.get(
				WriteDb,
				WriteStmt::DeleteExclByFilterId,
				WriteSql(WriteStmt::DeleteExclByFilterId));
			auto *delFilter = WriteStmts.get(
				WriteDb,
				WriteStmt::DeleteFilterById,
				WriteSql(WriteStmt::DeleteFilterById));
			for (const auto &id : removeFiltersById) {
				{
					ScopedReset reset(delExcl);
					BindBlob(delExcl, 1, id);
					StepExpectDone(WriteDb, delExcl);
				}
				{
					ScopedReset reset(delFilter);
					BindBlob(delFilter, 1, id);
					StepExpectDone(WriteDb, delFilter);
				}
			}
		}
		if (!filterOverrides.empty()) {
			auto *stmt = WriteStmts.get(
				WriteDb,
				WriteStmt::UpdateFilter,
				WriteSql(WriteStmt::UpdateFilter));
			for (const auto &filter : filterOverrides) {
				ScopedReset reset(stmt);
				BindText(stmt, 1, filter.text);
				sqlite3_bind_int(stmt, 2, filter.enabled ? 1 : 0);
				sqlite3_bind_int(stmt, 3, filter.reversed ? 1 : 0);
				sqlite3_bind_int(stmt, 4, filter.caseInsensitive ? 1 : 0);
				BindOptionalDialogId(stmt, 5, filter.dialogId);
				BindBlob(stmt, 6, filter.id);
				StepExpectDone(WriteDb, stmt);
			}
		}
		if (!newExclusions.empty()) {
			auto *stmt = WriteStmts.get(
				WriteDb,
				WriteStmt::InsertExclusion,
				WriteSql(WriteStmt::InsertExclusion));
			for (const auto &exclusion : newExclusions) {
				ScopedReset reset(stmt);
				sqlite3_bind_int64(stmt, 1, exclusion.dialogId);
				BindBlob(stmt, 2, exclusion.filterId);
				StepExpectDone(WriteDb, stmt);
			}
		}
		if (!removeExclusions.empty()) {
			auto *stmt = WriteStmts.get(
				WriteDb,
				WriteStmt::DeleteExclusionPair,
				WriteSql(WriteStmt::DeleteExclusionPair));
			for (const auto &exclusion : removeExclusions) {
				ScopedReset reset(stmt);
				BindBlob(stmt, 1, exclusion.filterId);
				sqlite3_bind_int64(stmt, 2, exclusion.dialogId);
				StepExpectDone(WriteDb, stmt);
			}
		}
		tx.commit();
		RefreshFilterFlagsLocked(WriteDb);
		return true;
	} catch (const std::exception &ex) {
		LOG(("Failed to apply regex filter changes: %1").arg(ex.what()));
		return false;
	}
}

bool addRegexFilter(const RegexFilter &filter) {
	const auto lock = std::lock_guard(WriteMutex);
	if (!WriteDb || !Ready.load(std::memory_order_acquire)) {
		return false;
	}
	try {
		Transaction tx(WriteDb);
		auto *stmt = WriteStmts.get(
			WriteDb,
			WriteStmt::ReplaceFilter,
			WriteSql(WriteStmt::ReplaceFilter));
		ScopedReset reset(stmt);
		BindBlob(stmt, 1, filter.id);
		BindText(stmt, 2, filter.text);
		sqlite3_bind_int(stmt, 3, filter.enabled ? 1 : 0);
		sqlite3_bind_int(stmt, 4, filter.reversed ? 1 : 0);
		sqlite3_bind_int(stmt, 5, filter.caseInsensitive ? 1 : 0);
		BindOptionalDialogId(stmt, 6, filter.dialogId);
		StepExpectDone(WriteDb, stmt);
		tx.commit();
		RefreshFilterFlagsLocked(WriteDb);
		return true;
	} catch (const std::exception &ex) {
		LOG(("Failed to save regex filter for some reason: %1").arg(ex.what()));
		return false;
	}
}

bool addRegexExclusion(const RegexFilterGlobalExclusion &exclusion) {
	const auto lock = std::lock_guard(WriteMutex);
	if (!WriteDb || !Ready.load(std::memory_order_acquire)) {
		return false;
	}
	try {
		Transaction tx(WriteDb);
		auto *stmt = WriteStmts.get(
			WriteDb,
			WriteStmt::InsertExclusion,
			WriteSql(WriteStmt::InsertExclusion));
		ScopedReset reset(stmt);
		sqlite3_bind_int64(stmt, 1, exclusion.dialogId);
		BindBlob(stmt, 2, exclusion.filterId);
		StepExpectDone(WriteDb, stmt);
		tx.commit();
		RefreshFilterFlagsLocked(WriteDb);
		return true;
	} catch (const std::exception &ex) {
		LOG(("Failed to save regex filter exclusion for some reason: %1").arg(ex.what()));
		return false;
	}
}

bool updateRegexFilter(const RegexFilter &filter) {
	const auto lock = std::lock_guard(WriteMutex);
	if (!WriteDb || !Ready.load(std::memory_order_acquire)) {
		return false;
	}
	try {
		auto *stmt = WriteStmts.get(
			WriteDb,
			WriteStmt::UpdateFilter,
			WriteSql(WriteStmt::UpdateFilter));
		ScopedReset reset(stmt);
		BindText(stmt, 1, filter.text);
		sqlite3_bind_int(stmt, 2, filter.enabled ? 1 : 0);
		sqlite3_bind_int(stmt, 3, filter.reversed ? 1 : 0);
		sqlite3_bind_int(stmt, 4, filter.caseInsensitive ? 1 : 0);
		BindOptionalDialogId(stmt, 5, filter.dialogId);
		BindBlob(stmt, 6, filter.id);
		StepExpectDone(WriteDb, stmt);
		RefreshFilterFlagsLocked(WriteDb);
		return true;
	} catch (const std::exception &ex) {
		LOG(("Failed to update regex filter for some reason: %1").arg(ex.what()));
		return false;
	}
}

bool deleteExclusion(ID dialogId, const std::vector<char> &filterId) {
	const auto lock = std::lock_guard(WriteMutex);
	if (!WriteDb || !Ready.load(std::memory_order_acquire)) {
		return false;
	}
	try {
		auto *stmt = WriteStmts.get(
			WriteDb,
			WriteStmt::DeleteExclusionPair,
			WriteSql(WriteStmt::DeleteExclusionPair));
		ScopedReset reset(stmt);
		BindBlob(stmt, 1, filterId);
		sqlite3_bind_int64(stmt, 2, dialogId);
		StepExpectDone(WriteDb, stmt);
		RefreshFilterFlagsLocked(WriteDb);
		return true;
	} catch (const std::exception &ex) {
		LOG(("Failed to delete regex filter exclusion for some reason: %1").arg(ex.what()));
		return false;
	}
}

bool deleteAllFilters() {
	const auto lock = std::lock_guard(WriteMutex);
	if (!WriteDb || !Ready.load(std::memory_order_acquire)) {
		return false;
	}
	try {
		auto *stmt = WriteStmts.get(
			WriteDb,
			WriteStmt::DeleteAllFilters,
			WriteSql(WriteStmt::DeleteAllFilters));
		ScopedReset reset(stmt);
		StepExpectDone(WriteDb, stmt);
		RefreshFilterFlagsLocked(WriteDb);
		return true;
	} catch (const std::exception &ex) {
		LOG(("Failed to delete all regex filter for some reason: %1").arg(ex.what()));
		return false;
	}
}

bool deleteAllExclusions() {
	const auto lock = std::lock_guard(WriteMutex);
	if (!WriteDb || !Ready.load(std::memory_order_acquire)) {
		return false;
	}
	try {
		auto *stmt = WriteStmts.get(
			WriteDb,
			WriteStmt::DeleteAllExclusions,
			WriteSql(WriteStmt::DeleteAllExclusions));
		ScopedReset reset(stmt);
		StepExpectDone(WriteDb, stmt);
		RefreshFilterFlagsLocked(WriteDb);
		return true;
	} catch (const std::exception &ex) {
		LOG(("Failed to delete all regex filter exclusions for some reason: %1").arg(ex.what()));
		return false;
	}
}

bool hasFilters() {
	if (FilterFlagsKnown.load(std::memory_order_acquire)) {
		return CachedHasFilters.load(std::memory_order_acquire);
	}
	ReaderGuard reader;
	if (!reader) {
		return false;
	}
	try {
		auto *stmt = reader.stmt(ReadStmt::HasAnyFilter);
		ScopedReset reset(stmt);
		const auto found = (sqlite3_step(stmt) == SQLITE_ROW);
		CachedHasFilters.store(found, std::memory_order_release);
		return found;
	} catch (const std::exception &ex) {
		LOG(("Failed to check if there's any filters: %1").arg(ex.what()));
		return false;
	}
}

bool hasPerDialogFilters() {
	if (FilterFlagsKnown.load(std::memory_order_acquire)) {
		return CachedHasPerDialogFilters.load(std::memory_order_acquire);
	}
	ReaderGuard reader;
	if (!reader) {
		return false;
	}
	try {
		bool found = false;
		{
			auto *stmt = reader.stmt(ReadStmt::HasScopedFilter);
			ScopedReset reset(stmt);
			found = (sqlite3_step(stmt) == SQLITE_ROW);
		}
		if (!found) {
			auto *stmt = reader.stmt(ReadStmt::HasAnyExclusion);
			ScopedReset reset(stmt);
			found = (sqlite3_step(stmt) == SQLITE_ROW);
		}
		CachedHasPerDialogFilters.store(found, std::memory_order_release);
		return found;
	} catch (const std::exception &ex) {
		LOG(("Failed to check if there's any filters: %1").arg(ex.what()));
		return false;
	}
}

} // namespace LuxuryDatabase
