"""Test actual luxury_database.cpp migration, schema guards, and recovery controls
against bundled SQLite 3.53.4 (with FTS5) and LZ4 on disposable databases.
Run: python tools/tests/database_migration.py [--cc gcc --cxx g++]
Not a Qt client/profile or UI test.
"""
from pathlib import Path
import argparse
import os
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SQLITE_C = ROOT / 'Telegram/SourceFiles/luxury/libs/sqlite/sqlite3.c'
LZ4_C = ROOT / 'Telegram/ThirdParty/lz4/lib/lz4.c'
LZ4_INC = ROOT / 'Telegram/ThirdParty/lz4/lib'


def write_stubs(stub_dir: Path) -> None:
    (stub_dir / 'base').mkdir(parents=True, exist_ok=True)
    (stub_dir / 'crl').mkdir(parents=True, exist_ok=True)
    (stub_dir / 'gsl').mkdir(parents=True, exist_ok=True)

    (stub_dir / 'QString').write_text(r'''#pragma once
#include <cctype>
#include <string>
#include <vector>
#ifdef _WIN32
#ifndef NOMINMAX
#define NOMINMAX
#endif
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#endif

namespace Qt {
enum CaseSensitivity { CaseInsensitive, CaseSensitive };
}

struct QString {
	std::string utf8;

	QString() = default;
	QString(const char *s) : utf8(s ? s : "") {}
	QString(std::string s) : utf8(std::move(s)) {}

	static QString fromStdString(const std::string &s) { return QString(s); }
	static QString fromUtf8(const char *s, int len = -1) {
		if (!s) return QString();
		if (len < 0) return QString(std::string(s));
		return len > 0 ? QString(std::string(s, static_cast<std::size_t>(len))) : QString();
	}
	std::string toStdString() const { return utf8; }

	QString arg(const QString &v) const {
		auto out = utf8;
		const auto pos = out.find("%1");
		if (pos != std::string::npos) out.replace(pos, 2, v.utf8);
		return QString(std::move(out));
	}
	QString arg(long long v) const { return arg(QString(std::to_string(v))); }
	QString arg(int v) const { return arg(QString(std::to_string(v))); }
	QString arg(const char *v) const { return arg(QString(v ? v : "")); }

	QString operator+(const QString &o) const { return QString(utf8 + o.utf8); }
	bool operator==(const QString &o) const { return utf8 == o.utf8; }

	bool contains(const QString &other, Qt::CaseSensitivity cs) const {
#ifdef _WIN32
		auto toWide = [](const std::string &u) {
			if (u.empty()) return std::wstring();
			int n = MultiByteToWideChar(CP_UTF8, 0, u.data(), int(u.size()), nullptr, 0);
			std::wstring w(n, L'\0');
			MultiByteToWideChar(CP_UTF8, 0, u.data(), int(u.size()), w.data(), n);
			return w;
		};
		auto a = toWide(utf8);
		auto b = toWide(other.utf8);
		if (cs == Qt::CaseInsensitive) {
			if (!a.empty()) CharLowerBuffW(a.data(), DWORD(a.size()));
			if (!b.empty()) CharLowerBuffW(b.data(), DWORD(b.size()));
		}
		return a.find(b) != std::wstring::npos;
#else
		if (other.utf8.empty()) return true;
		if (cs == Qt::CaseSensitive) return utf8.find(other.utf8) != std::string::npos;
		auto fold = [](unsigned char c) -> unsigned char { return static_cast<unsigned char>(std::tolower(c)); };
		return std::search(utf8.begin(), utf8.end(), other.utf8.begin(), other.utf8.end(),
			[&](char a, char b) { return fold(a) == fold(b); }) != utf8.end();
#endif
	}
};

inline QString operator""_q(const char16_t *s, std::size_t n) {
	if (!s || n == 0) return {};
#ifdef _WIN32
	int bytes = WideCharToMultiByte(CP_UTF8, 0, reinterpret_cast<const wchar_t*>(s), int(n), nullptr, 0, nullptr, nullptr);
	std::string out(bytes, '\0');
	WideCharToMultiByte(CP_UTF8, 0, reinterpret_cast<const wchar_t*>(s), int(n), out.data(), bytes, nullptr, nullptr);
	return QString(std::move(out));
#else
	std::string out;
	for (std::size_t i = 0; i < n; ++i) out.push_back(static_cast<char>(s[i] & 0x7f));
	return QString(std::move(out));
#endif
}
''', encoding='utf-8')

    (stub_dir / 'QFile').write_text(r'''#pragma once
#include <QString>
#include <cstdio>
#include <filesystem>

struct QFile {
	static bool exists(const QString &path) {
		std::error_code ec;
		return std::filesystem::exists(std::filesystem::path(path.utf8), ec);
	}
	static bool rename(const QString &from, const QString &to) {
		std::error_code ec;
		std::filesystem::rename(
			std::filesystem::path(from.utf8),
			std::filesystem::path(to.utf8),
			ec);
		return !ec;
	}
};
''', encoding='utf-8')

    (stub_dir / 'base/basic_types.h').write_text(r'''#pragma once
#include <QString>
#include <functional>
template <typename Signature>
using FnMut = std::function<Signature>;
template <typename Signature>
using Fn = std::function<Signature>;
''', encoding='utf-8')

    (stub_dir / 'base/debug_log.h').write_text(r'''#pragma once
#define LOG(msg) do { (void)(QString msg); } while (false)
''', encoding='utf-8')

    (stub_dir / 'base/unixtime.h').write_text(r'''#pragma once
namespace base::unixtime {
inline long long now() { return 1700000000LL; }
}
''', encoding='utf-8')

    (stub_dir / 'gsl/gsl').write_text(r'''#pragma once
#include <utility>
namespace gsl {
template <typename F>
struct FinalAction {
	F f;
	bool active = true;
	explicit FinalAction(F &&fn) : f(std::move(fn)) {}
	~FinalAction() { if (active) f(); }
	FinalAction(const FinalAction &) = delete;
	FinalAction &operator=(const FinalAction &) = delete;
};
template <typename F>
auto finally(F &&f) { return FinalAction<std::decay_t<F>>(std::forward<F>(f)); }
}
''', encoding='utf-8')

    (stub_dir / 'crl/crl_queue.h').write_text(r'''#pragma once
#include <condition_variable>
#include <deque>
#include <functional>
#include <mutex>
#include <thread>

namespace crl {
class queue final {
public:
	queue() : _worker([this] { run(); }) {}
	~queue() {
		{
			std::lock_guard lock(_mutex);
			_stop = true;
		}
		_cv.notify_all();
		if (_worker.joinable()) _worker.join();
	}
	template <typename F>
	void async(F &&fn) {
		{
			std::lock_guard lock(_mutex);
			_tasks.emplace_back(std::forward<F>(fn));
		}
		_cv.notify_one();
	}
	template <typename F>
	void sync(F &&fn) {
		std::mutex doneMutex;
		std::condition_variable doneCv;
		bool done = false;
		async([&] {
			fn();
			std::lock_guard lock(doneMutex);
			done = true;
			doneCv.notify_one();
		});
		std::unique_lock lock(doneMutex);
		doneCv.wait(lock, [&] { return done; });
	}
private:
	void run() {
		while (true) {
			std::function<void()> task;
			{
				std::unique_lock lock(_mutex);
				_cv.wait(lock, [&] { return _stop || !_tasks.empty(); });
				if (_stop && _tasks.empty()) return;
				task = std::move(_tasks.front());
				_tasks.pop_front();
			}
			task();
		}
	}
	std::mutex _mutex;
	std::condition_variable _cv;
	std::deque<std::function<void()>> _tasks;
	bool _stop = false;
	std::thread _worker;
};
}
''', encoding='utf-8')


TEST_CPP = r'''
#include <cassert>
#include <filesystem>
#include <iostream>
#include <set>
#include <stdexcept>
#include <string>
#include <vector>

#include "Telegram/SourceFiles/luxury/data/luxury_database.cpp"

namespace fs = std::filesystem;

void require(bool value, const char *message) {
	if (!value) throw std::runtime_error(message);
}

void rawExec(sqlite3 *db, const std::string &sql) {
	ExecSql(db, sql);
}

std::string legacy16Schema() {
	return R"SQL(CREATE TABLE DeletedMessage (
		fakeId INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
		userId INTEGER NOT NULL, dialogId INTEGER NOT NULL, groupedId INTEGER NOT NULL,
		peerId INTEGER NOT NULL, fromId INTEGER NOT NULL, topicId INTEGER NOT NULL,
		messageId INTEGER NOT NULL, date INTEGER NOT NULL, flags INTEGER NOT NULL,
		editDate INTEGER NOT NULL, views INTEGER NOT NULL, postAuthor TEXT NOT NULL DEFAULT '',
		entityCreateDate INTEGER NOT NULL, text TEXT NOT NULL, textEntities BLOB NOT NULL))SQL";
}

std::string full30Schema(const std::string &table) {
	return "CREATE TABLE " + table + R"SQL( (
		fakeId INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
		userId INTEGER NOT NULL, dialogId INTEGER NOT NULL, groupedId INTEGER NOT NULL,
		peerId INTEGER NOT NULL, fromId INTEGER NOT NULL, topicId INTEGER NOT NULL,
		messageId INTEGER NOT NULL, date INTEGER NOT NULL, flags INTEGER NOT NULL,
		editDate INTEGER NOT NULL, views INTEGER NOT NULL, postAuthor TEXT NOT NULL DEFAULT '',
		entityCreateDate INTEGER NOT NULL, text TEXT NOT NULL, textEntities BLOB NOT NULL,
		fwdPostAuthor TEXT NOT NULL, replyFlags INTEGER NOT NULL, replyMessageId INTEGER NOT NULL,
		replyPeerId INTEGER NOT NULL, replyTopId INTEGER NOT NULL, replyForumTopic INTEGER NOT NULL,
		replySerialized BLOB NOT NULL, mediaPath TEXT NOT NULL, hqThumbPath TEXT NOT NULL,
		documentType INTEGER NOT NULL, documentSerialized BLOB NOT NULL, thumbsSerialized BLOB NOT NULL,
		documentAttributesSerialized BLOB NOT NULL, mimeType TEXT NOT NULL))SQL";
}

std::string ayugram33Schema(const std::string &table) {
	return "CREATE TABLE " + table + R"SQL( (
		fakeId INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
		userId INTEGER NOT NULL, dialogId INTEGER NOT NULL, groupedId INTEGER NOT NULL,
		peerId INTEGER NOT NULL, fromId INTEGER NOT NULL, topicId INTEGER NOT NULL,
		messageId INTEGER NOT NULL, date INTEGER NOT NULL, flags INTEGER NOT NULL,
		editDate INTEGER NOT NULL, views INTEGER NOT NULL, fwdFlags INTEGER NOT NULL,
		fwdFromId INTEGER NOT NULL, fwdName TEXT NOT NULL, fwdDate INTEGER NOT NULL,
		fwdPostAuthor TEXT NOT NULL, replyFlags INTEGER NOT NULL, replyMessageId INTEGER NOT NULL,
		replyPeerId INTEGER NOT NULL, replyTopId INTEGER NOT NULL, replyForumTopic INTEGER NOT NULL,
		replySerialized BLOB NOT NULL, entityCreateDate INTEGER NOT NULL, text TEXT NOT NULL,
		textEntities BLOB NOT NULL, mediaPath TEXT NOT NULL, hqThumbPath TEXT NOT NULL,
		documentType INTEGER NOT NULL, documentSerialized BLOB NOT NULL, thumbsSerialized BLOB NOT NULL,
		documentAttributesSerialized BLOB NOT NULL, mimeType TEXT NOT NULL))SQL";
}

void insertRow(sqlite3 *db, bool full) {
	rawExec(db, "INSERT INTO DeletedMessage(fakeId,userId,dialogId,groupedId,peerId,fromId,topicId,messageId,date,flags,editDate,views,postAuthor,entityCreateDate,text,textEntities"
		+ std::string(full ? ",fwdPostAuthor,replyFlags,replyMessageId,replyPeerId,replyTopId,replyForumTopic,replySerialized,mediaPath,hqThumbPath,documentType,documentSerialized,thumbsSerialized,documentAttributesSerialized,mimeType" : "")
		+ ") VALUES(7,11,33,0,33,33,0,99,1,0,0,0,'author-A',1,'saved-A',x'0011'"
		+ std::string(full ? ",'forward-A',9,22,44,55,1,x'12','media-A','thumb-A',2,x'34',x'56',x'78','type-A'" : "") + ")");
}

void insertAyugram33(sqlite3 *db, const std::string &table) {
	rawExec(db, "INSERT INTO " + table + " VALUES(7,11,33,0,33,33,0,99,1,0,0,0,"
		"1,44,'fwd-name',5,'fwd-author',9,22,44,55,1,x'12',1,'saved-A',x'0011',"
		"'media-A','thumb-A',2,x'34',x'56',x'78','type-A')");
}

std::set<std::string> columnNames(sqlite3 *db, const std::string &table) {
	const auto sql = "PRAGMA table_xinfo(" + table + ")";
	auto stmt = PrepareStmt(db, sql.c_str());
	std::set<std::string> out;
	while (sqlite3_step(stmt.get()) == SQLITE_ROW) {
		out.emplace(ReadText(stmt.get(), 1));
	}
	return out;
}

int denyDrop(void*, int action, const char*, const char*, const char*, const char*) {
	return action == SQLITE_DROP_TABLE ? SQLITE_DENY : SQLITE_OK;
}

std::size_t countBackupFiles(const fs::path &tdataDir) {
	std::size_t count = 0;
	for (const auto &entry : fs::directory_iterator(tdataDir)) {
		const auto name = entry.path().filename().string();
		if (name.starts_with("ayudata_") && name.ends_with(".db")) {
			++count;
		}
	}
	return count;
}

void resetTdata(const fs::path &workDir) {
	fs::current_path(workDir);
	fs::remove_all(workDir / "tdata");
	fs::create_directories(workDir / "tdata");
}

void runScenarioCases(const fs::path &baseDir) {
	for (int scenario = 0; scenario != 18; ++scenario) {
		const auto caseDir = baseDir / ("case_" + std::to_string(scenario));
		fs::create_directories(caseDir);
		resetTdata(caseDir);

		const bool full = (scenario == 2 || scenario == 8 || scenario == 9 || scenario == 17);
		const bool fresh = (scenario == 3);
		if (!fresh) {
			sqlite3 *db = nullptr;
			require(sqlite3_open("./tdata/ayudata.db", &db) == SQLITE_OK, "Open scenario db");
			if (full) {
				rawExec(db, full30Schema("DeletedMessage"));
			} else {
				auto schema = legacy16Schema();
				if (scenario == 15) {
					schema.insert(schema.size() - 1,
						", futureField TEXT GENERATED ALWAYS AS (text || '-stored') STORED");
				}
				rawExec(db, schema);
			}
			insertRow(db, full);
			if (scenario == 4) {
				rawExec(db, "ALTER TABLE DeletedMessage ADD COLUMN mediaPath TEXT NOT NULL DEFAULT 'media-A'");
			} else if (scenario == 5) {
				rawExec(db, "ALTER TABLE DeletedMessage ADD COLUMN replyFlags INTEGER NOT NULL DEFAULT 9");
			} else if (scenario == 6 || scenario == 9) {
				rawExec(db, "ALTER TABLE DeletedMessage ADD COLUMN futureField TEXT NOT NULL DEFAULT 'preserve-me'");
			} else if (scenario == 7) {
				rawExec(db, "ALTER TABLE DeletedMessage DROP COLUMN text");
			} else if (scenario == 8) {
				rawExec(db, "ALTER TABLE DeletedMessage RENAME COLUMN views TO oldViews");
				rawExec(db, "ALTER TABLE DeletedMessage ADD COLUMN views TEXT NOT NULL DEFAULT '0'");
				rawExec(db, "ALTER TABLE DeletedMessage DROP COLUMN oldViews");
			} else if (scenario == 11) {
				rawExec(db, "CREATE TABLE DeletedMessage_luxury_new(marker TEXT)");
				rawExec(db, "INSERT INTO DeletedMessage_luxury_new VALUES('unrelated')");
			} else if (scenario == 12 || scenario == 13) {
				rawExec(db, "UPDATE sqlite_sequence SET seq=100 WHERE name='DeletedMessage'");
				if (scenario == 13) {
					rawExec(db, "DELETE FROM DeletedMessage");
				}
			}
			if (scenario == 14 || scenario == 17) {
				rawExec(db, "ALTER TABLE DeletedMessage ADD COLUMN futureField TEXT GENERATED ALWAYS AS (text || '-virtual') VIRTUAL");
			} else if (scenario == 16) {
				rawExec(db, "ALTER TABLE DeletedMessage ADD COLUMN mediaPath TEXT GENERATED ALWAYS AS (text) VIRTUAL");
			}
			sqlite3_close(db);
		}

		if (scenario == 10) {
			// Verify ConvergeMessageTables on 16-column DeletedMessage performs
			// zero DROP TABLE operations even when SQLITE_DROP_TABLE is denied.
			sqlite3 *db = nullptr;
			require(sqlite3_open("./tdata/ayudata.db", &db) == SQLITE_OK, "Open scenario 10");
			sqlite3_set_authorizer(db, denyDrop, nullptr);
			ConvergeFailed = false;
			ConvergeMessageTables(db);
			require(!ConvergeFailed, "Scenario 10 must not require DROP TABLE");
			sqlite3_set_authorizer(db, nullptr, nullptr);
			sqlite3_close(db);
		}

		LuxuryDatabase::initialize();
		// Blocked schemas: unknown futureField, dropped text, incompatible views TEXT, generated columns.
		const bool blocked = (scenario >= 6 && scenario <= 9) || scenario >= 14;
		require(ConvergeFailed == blocked, "Wrong ConvergeFailed state");
		require(Ready.load() == !blocked, "Wrong Ready state");
		require(countBackupFiles(caseDir / "tdata") == 0, "Backup move must not trigger on converge checks");

		if (!blocked) {
			// Drive background FTS backfill to completion when starting from non-empty DB.
			while (!FtsReady.load()) {
				RunFtsBackfillStep();
			}
			const auto expectedInitial = (fresh || scenario == 13) ? 0 : 1;
			require(LuxuryDatabase::countDeletedMessages(11, 33) == expectedInitial, "Saved count wrong");
			if (expectedInitial == 1) {
				const auto rows = LuxuryDatabase::getDeletedMessages(11, 33, 0, 0, 0, 50, "saved");
				require(rows.size() == 1 && rows[0].messageId == 99 && rows[0].postAuthor == "author-A"
					&& rows[0].textEntities == std::vector<char>({0, 17}), "Fts search after migration failed");
			}

			auto extra = DeletedMessage();
			extra.userId = 11;
			extra.dialogId = 33;
			extra.messageId = 200;
			extra.text = "newly inserted after upgrade";
			LuxuryDatabase::addDeletedMessage(std::move(extra));
			const auto afterRows = LuxuryDatabase::getDeletedMessages(11, 33, 0, 0, 0, 50);
			require(afterRows.size() == std::size_t(expectedInitial + 1), "Insert after migration failed");
			if (scenario == 12 || scenario == 13) {
				require(afterRows.front().fakeId == 101, "Autoincrement high-water mark lost");
			}
		}

		LuxuryDatabase::shutdown();

		sqlite3 *checkDb = nullptr;
		require(sqlite3_open("./tdata/ayudata.db", &checkDb) == SQLITE_OK, "Reopen checkDb");
		const auto cols = columnNames(checkDb, "DeletedMessage");
		if (blocked) {
			require(!cols.contains("packed"), "Blocked schema must stay untouched");
		} else if (full) {
			require(cols.size() == 31, "30-col DeletedMessage should gain only packed without rewrite");
			auto stmt = PrepareStmt(checkDb, "SELECT mediaPath, replyFlags, fwdPostAuthor, documentSerialized FROM DeletedMessage WHERE fakeId = 7");
			require(sqlite3_step(stmt.get()) == SQLITE_ROW, "Row 7 missing");
			require(ReadText(stmt.get(), 0) == "media-A", "mediaPath lost");
			require(sqlite3_column_int(stmt.get(), 1) == 9, "replyFlags lost");
			require(ReadText(stmt.get(), 2) == "fwd-author" || ReadText(stmt.get(), 2) == "forward-A", "fwdPostAuthor lost");
			require(ReadBlob(stmt.get(), 3) == std::vector<char>({52}), "documentSerialized lost");
		} else {
			require(cols.size() == (scenario == 4 || scenario == 5 ? 18 : 17),
				"16-col DeletedMessage must stay compact without adding 14 dead columns");
		}
		if (scenario == 11) {
			auto stmt = PrepareStmt(checkDb, "SELECT marker FROM DeletedMessage_luxury_new WHERE marker='unrelated'");
			require(sqlite3_step(stmt.get()) == SQLITE_ROW, "Unrelated _luxury_new table touched");
		}
		sqlite3_close(checkDb);
		std::cout << "case " << scenario << (blocked ? " safely blocked" : " preserved") << "\n";
	}
}

void runAyugramCases(const fs::path &baseDir) {
	for (int scenario = 0; scenario != 4; ++scenario) {
		const auto caseDir = baseDir / ("ayugram_" + std::to_string(scenario));
		fs::create_directories(caseDir);
		resetTdata(caseDir);

		{
			sqlite3 *db = nullptr;
			require(sqlite3_open("./tdata/ayudata.db", &db) == SQLITE_OK, "Open AyuGram fixture");
			if (scenario == 0) {
				rawExec(db, ayugram33Schema("DeletedMessage"));
				insertAyugram33(db, "DeletedMessage");
			}
			rawExec(db, ayugram33Schema("EditedMessage"));
			insertAyugram33(db, "EditedMessage");
			if (scenario == 2) {
				rawExec(db, "ALTER TABLE EditedMessage ADD COLUMN postAuthor TEXT NOT NULL DEFAULT ''");
				rawExec(db, "UPDATE EditedMessage SET postAuthor='author-E'");
			} else if (scenario == 3) {
				rawExec(db, "ALTER TABLE EditedMessage ADD COLUMN futureField TEXT NOT NULL DEFAULT 'keep'");
			}
			sqlite3_close(db);
		}

		// Also verify EditedMessage rewrite blocks cleanly when DROP TABLE is denied.
		if (scenario == 1) {
			sqlite3 *probeDb = nullptr;
			require(sqlite3_open("./tdata/ayudata.db", &probeDb) == SQLITE_OK, "Open probe");
			sqlite3_set_authorizer(probeDb, denyDrop, nullptr);
			ConvergeFailed = false;
			bool threw = false;
			try {
				ConvergeMessageTables(probeDb);
			} catch (const std::exception &) {
				threw = true;
			}
			require(threw && ConvergeFailed, "denyDrop must block EditedMessage table swap");
			sqlite3_set_authorizer(probeDb, nullptr, nullptr);
			sqlite3_close(probeDb);
		}

		LuxuryDatabase::initialize();
		const bool blocked = (scenario == 3);
		require(ConvergeFailed == blocked && Ready.load() == !blocked, "AyuGram fail-closed mismatch");
		require(countBackupFiles(caseDir / "tdata") == 0, "Backup move must not trigger on AyuGram converge");

		if (!blocked) {
			const auto edits = LuxuryDatabase::getEditedMessages(11, 33, 99, 0, 0, 50);
			require(edits.size() == 1 && edits[0].text == "saved-A"
				&& edits[0].textEntities == std::vector<char>({0, 17}), "AyuGram edit lost");
			require(edits[0].postAuthor == (scenario == 2 ? "author-E" : ""), "AyuGram postAuthor mismatch");

			EditedMessage added;
			added.userId = 11;
			added.dialogId = 33;
			added.messageId = 99;
			added.text = "edit-after-upgrade";
			LuxuryDatabase::addEditedMessage(added);
			require(LuxuryDatabase::countEditedMessagesForDialog(11, 33) == 2, "Edited count wrong");

			if (scenario == 0) {
				const auto deleted = LuxuryDatabase::getDeletedMessages(11, 33, 0, 0, 0, 50);
				require(deleted.size() == 1 && deleted[0].text == "saved-A" && deleted[0].postAuthor.empty(),
					"AyuGram deleted row lost");
				DeletedMessage extraDel;
				extraDel.userId = 11;
				extraDel.dialogId = 33;
				extraDel.messageId = 100;
				extraDel.text = "deleted-after-33col-upgrade";
				LuxuryDatabase::addDeletedMessage(std::move(extraDel));
				require(LuxuryDatabase::countDeletedMessages(11, 33) == 2, "33-col DeletedMessage insert failed");
			}
		}

		LuxuryDatabase::shutdown();

		sqlite3 *checkDb = nullptr;
		require(sqlite3_open("./tdata/ayudata.db", &checkDb) == SQLITE_OK, "Open AyuGram check");
		const auto editCols = columnNames(checkDb, "EditedMessage");
		if (blocked) {
			require(editCols.contains("futureField"), "Blocked AyuGram schema touched");
		} else {
			require(editCols.size() == 17 && !editCols.contains("fwdFlags"), "EditedMessage not compacted to 17 cols");
		}
		sqlite3_close(checkDb);
		std::cout << "ayugram " << scenario << (blocked ? " safely blocked" : " preserved") << "\n";
	}
}

void runCorruptionRecoveryCase(const fs::path &baseDir) {
	const auto caseDir = baseDir / "corrupt";
	fs::create_directories(caseDir);
	resetTdata(caseDir);
	{
		FILE *f = std::fopen("./tdata/ayudata.db", "wb");
		require(f != nullptr, "Create corrupt file");
		const char junk[] = "not a sqlite database file at all";
		std::fwrite(junk, 1, sizeof(junk), f);
		std::fclose(f);
	}
	LuxuryDatabase::initialize();
	require(Ready.load() && !ConvergeFailed, "Corrupt db recovery failed");
	require(countBackupFiles(caseDir / "tdata") == 1, "Corrupt db backup was not created");
	LuxuryDatabase::shutdown();
	std::cout << "corrupt db recovered into fresh schema\n";
}

void runUnseededAndMetaEdgeCases(const fs::path &baseDir) {
	{
		const auto emptyDir = baseDir / "edge_empty_legacy_edit";
		fs::create_directories(emptyDir);
		resetTdata(emptyDir);
		sqlite3 *db = nullptr;
		require(sqlite3_open("./tdata/ayudata.db", &db) == SQLITE_OK, "Open empty edge db");
		rawExec(db, legacy16Schema());
		rawExec(db, ayugram33Schema("EditedMessage"));
		sqlite3_close(db);
		LuxuryDatabase::initialize();
		require(Ready.load() && !ConvergeFailed, "Empty legacy EditedMessage rewrite failed");
		LuxuryDatabase::shutdown();
	}

	const auto caseDir = baseDir / "edge_cases";
	fs::create_directories(caseDir);
	resetTdata(caseDir);
	{
		sqlite3 *db = nullptr;
		require(sqlite3_open("./tdata/ayudata.db", &db) == SQLITE_OK, "Open edge case db");
		rawExec(db, legacy16Schema());
		rawExec(db, ayugram33Schema("EditedMessage"));
		insertRow(db, false);
		insertAyugram33(db, "EditedMessage");
		rawExec(db, "CREATE TABLE LuxuryMeta (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL) WITHOUT ROWID");
		rawExec(db, "INSERT INTO LuxuryMeta (key, value) VALUES ('fts_format', 'pua4_none_v1'), ('fts_backfill_next_id', 'corrupted-int')");
		sqlite3_close(db);
	}
	LuxuryDatabase::initialize();
	require(Ready.load() && !ConvergeFailed, "Edge case init failed");
	require(countBackupFiles(caseDir / "tdata") == 0, "Corrupt fts_backfill_next_id must recover in-place without wiping DB");
	LuxuryDatabase::clearDeletedMessages(11, 33, 0);
	require(LuxuryDatabase::countDeletedMessages(11, 33) == 0, "Clear deleted failed");
	require(LuxuryDatabase::countEditedMessagesForDialog(11, 33) == 1,
		"clearDeletedMessages clobbered unseeded editedCount");
	LuxuryDatabase::shutdown();
	std::cout << "edge cases preserved\n";
}

int main(int argc, char **argv) {
	require(argc == 2, "Need disposable directory");
	const fs::path baseDir(argv[1]);
	runScenarioCases(baseDir);
	runAyugramCases(baseDir);
	runCorruptionRecoveryCase(baseDir);
	runUnseededAndMetaEdgeCases(baseDir);
	std::cout << "PASS 24 production migration & recovery controls\n";
	return 0;
}
'''


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--cc', default=os.environ.get('CC') or shutil.which('gcc') or r'C:\Strawberry\c\bin\gcc.EXE')
    parser.add_argument('--cxx', default=os.environ.get('CXX') or shutil.which('g++') or r'C:\Strawberry\c\bin\g++.EXE')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='luxury-db-migration-') as directory:
        tmp = Path(directory)
        stubs = tmp / 'stubs'
        write_stubs(stubs)
        fixture = tmp / 'controls.cpp'
        fixture.write_text(TEST_CPP, encoding='utf-8')
        sqlite_obj = tmp / 'sqlite.o'
        lz4_obj = tmp / 'lz4.o'
        exe = tmp / ('controls.exe' if os.name == 'nt' else 'controls')
        link_libs = [] if os.name == 'nt' else ['-lpthread', '-ldl']
        for command in (
            [args.cc, '-O2', '-DSQLITE_ENABLE_FTS5', '-DSQLITE_DQS=0', '-DSQLITE_THREADSAFE=1',
             '-DSQLITE_DEFAULT_MEMSTATUS=0', '-DSQLITE_OMIT_LOAD_EXTENSION',
             '-c', str(SQLITE_C), '-o', str(sqlite_obj)],
            [args.cc, '-O2', '-c', str(LZ4_C), '-o', str(lz4_obj)],
            [args.cxx, '-std=c++20', '-O2', '-Wall', '-Wextra', '-Werror',
             '-I', str(stubs),
             '-I', str(ROOT),
             '-I', str(ROOT / 'Telegram/SourceFiles'),
             '-I', str(LZ4_INC),
             str(fixture), str(sqlite_obj), str(lz4_obj), *link_libs, '-o', str(exe)],
            [str(exe), str(tmp / 'work')],
        ):
            subprocess.run(command, check=True)
    print('Database migration: PASS (actual luxury_database.cpp + SQLite 3.53.4 FTS5 + LZ4; not native Qt UI)')


if __name__ == '__main__':
    main()
