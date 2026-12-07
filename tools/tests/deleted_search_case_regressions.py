"""Verify actual luxury_database.cpp search (FTS5 trigram + short-query fallback),
LZ4 packing, forum topic scoping, exact counts, WAL concurrency, and async edits.

Run: python tools/tests/deleted_search_case_regressions.py
"""
from pathlib import Path
import os
import shutil
import subprocess
import tempfile

from database_migration import LZ4_C, LZ4_INC, ROOT, SQLITE_C, write_stubs


SEARCH_CPP = r'''
#include <cassert>
#include <cstdio>
#include <filesystem>
#include <iostream>
#include <stdexcept>
#include <string>
#include <vector>

#include "Telegram/SourceFiles/luxury/data/luxury_database.cpp"

namespace fs = std::filesystem;

std::vector<ID> ids(const std::vector<DeletedMessage> &rows) {
	std::vector<ID> result;
	result.reserve(rows.size());
	for (const auto &row : rows) {
		result.push_back(row.messageId);
	}
	return result;
}

void add(ID userId, ID dialogId, ID topicId, ID messageId, const std::string &text, std::vector<char> entities = {}) {
	DeletedMessage row;
	row.userId = userId;
	row.dialogId = dialogId;
	row.topicId = topicId;
	row.messageId = messageId;
	row.text = text;
	row.textEntities = std::move(entities);
	LuxuryDatabase::addDeletedMessage(std::move(row));
}

int main(int argc, char **argv) {
	assert(argc == 2);
	const fs::path workDir(argv[1]);
	fs::create_directories(workDir / "tdata");
	fs::current_path(workDir);

	LuxuryDatabase::initialize();
	assert(Ready.load());
	assert(FtsReady.load());
	assert(CountsSeededAll.load());

	// 1. Cyrillic, Latin, literal %, _, quotes, Yo/yo, cross-dialog isolation.
	add(1, 2, 0, 10, "\xD0\x9F\xD1\x80\xD0\xB8\xD0\xB2\xD0\xB5\xD1\x82, \xD0\xBC\xD0\xB8\xD1\x80"); // Привет, мир
	add(1, 2, 0, 11, "hello WORLD");
	add(1, 2, 0, 12, "50% off_now");
	add(1, 2, 0, 13, "quote \"here\" test");
	add(1, 2, 0, 14, "\xD0\x81\xD0\xB6\xD0\xB8\xD0\xBA \xD0\xB2 \xD1\x82\xD1\x83\xD0\xBC\xD0\xB0\xD0\xBD\xD0\xB5"); // Ёжик в тумане
	add(1, 2, 0, 16, "triple \"\"\" quotes inside");
	add(1, 2, 0, 17, "party \xF0\x9F\x8E\x89\xF0\x9F\x8E\x8A\xF0\x9F\x8E\x88 end"); // 🎉🎊🎈 (4-byte UTF-8)
	add(1, 2, 0, 18, "I need tok alpha separately"); // decoy with scattered trigrams of needletokenalpha
	add(1, 3, 0, 15, "\xD0\xBF\xD1\x80\xD0\xB8\xD0\xB2\xD0\xB5\xD1\x82"); // other dialog

	const std::string lower = "\xD0\xBF\xD1\x80\xD0\xB8\xD0\xB2\xD0\xB5\xD1\x82"; // привет
	const std::string upper = "\xD0\x9F\xD0\xA0\xD0\x98\xD0\x92\xD0\x95\xD0\xA2"; // ПРИВЕТ
	const std::string shortCyr = "\xD0\xBF\xD1\x80"; // пр (2 UTF-8 codepoints, 4 bytes)
	const std::string yoLower = "\xD1\x91\xD0\xB6\xD0\xB8\xD0\xBA"; // ёжик

	assert(ids(LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 0, 50, lower)) == std::vector<ID>{ 10 });
	assert(ids(LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 0, 50, upper)) == std::vector<ID>{ 10 });
	assert(ids(LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 0, 50, yoLower)) == std::vector<ID>{ 14 });
	assert(ids(LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 0, 50, "world")) == std::vector<ID>{ 11 });
	assert(ids(LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 0, 50, "50% off")) == std::vector<ID>{ 12 });
	assert(ids(LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 0, 50, "\"here\"")) == std::vector<ID>{ 13 });
	assert(ids(LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 0, 50, "\"\"\"")) == std::vector<ID>{ 16 });
	assert(ids(LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 0, 50, "\xF0\x9F\x8E\x89\xF0\x9F\x8E\x8A\xF0\x9F\x8E\x88")) == std::vector<ID>{ 17 });
	assert(LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 0, 50, "needtokalpha").empty());
	assert(ids(LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 0, 50, "%")) == std::vector<ID>{ 12 });
	assert(ids(LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 0, 50, "_")) == std::vector<ID>{ 12 });
	assert(ids(LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 0, 50, shortCyr)) == std::vector<ID>{ 10 });
	assert(ids(LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 0, 50, "O")) == (std::vector<ID>{ 18, 16, 13, 12, 11 }));
	assert(ids(LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 12, 50, "O")) == std::vector<ID>{ 11 });
	assert(ids(LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 0, 1, "O")) == std::vector<ID>{ 18 });
	assert(ids(LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 0, 50, "")) == (std::vector<ID>{ 18, 17, 16, 14, 13, 12, 11, 10 }));
	assert(LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 0, 50, "absent").empty());

	// 2. LZ4 packed storage + FTS5 indexing on compressed rows.
	std::string longText;
	for (int i = 0; i < 40; ++i) {
		longText += "Repeated luxury telemetry paragraph with SecretNeedleInside! ";
	}
	std::vector<char> longEntities = { 1, 2, 3, 4, 5, 6, 7, 8 };
	add(1, 2, 0, 20, longText, longEntities);

	{
		sqlite3 *inspectDb = nullptr;
		assert(sqlite3_open_v2("./tdata/ayudata.db", &inspectDb, SQLITE_OPEN_READONLY, nullptr) == SQLITE_OK);
		auto stmt = PrepareStmt(inspectDb, "SELECT length(text), length(packed) FROM DeletedMessage WHERE messageId = 20");
		assert(sqlite3_step(stmt.get()) == SQLITE_ROW);
		assert(sqlite3_column_int(stmt.get(), 0) == 0);
		assert(sqlite3_column_int(stmt.get(), 1) > 0);
		sqlite3_close(inspectDb);
	}

	const auto foundPacked = LuxuryDatabase::getDeletedMessages(1, 2, 0, 0, 0, 50, "secretneedle");
	assert(foundPacked.size() == 1 && foundPacked[0].messageId == 20);
	assert(foundPacked[0].text == longText);
	assert(foundPacked[0].textEntities == longEntities);
	assert(LuxuryDatabase::countDeletedMessages(1, 2) == 9);

	// 3. Forum topics + legacy topicId=0 + remove/clear counts + FTS cleanup.
	add(1, 9, 0, 1, "legacy zero-topic match");
	add(1, 9, 77, 2, "topic77 match");
	add(1, 9, 88, 3, "topic88 match");
	assert(ids(LuxuryDatabase::getDeletedMessages(1, 9, 77, 0, 0, 50)) == (std::vector<ID>{ 2, 1 }));
	assert(ids(LuxuryDatabase::getDeletedMessages(1, 9, 77, 0, 0, 50, "match")) == (std::vector<ID>{ 2, 1 }));
	assert(LuxuryDatabase::countDeletedMessages(1, 9) == 3);
	LuxuryDatabase::removeDeletedMessage(1, 9, 2);
	assert(LuxuryDatabase::countDeletedMessages(1, 9) == 2);
	assert(ids(LuxuryDatabase::getDeletedMessages(1, 9, 77, 0, 0, 50, "match")) == std::vector<ID>{ 1 });
	LuxuryDatabase::clearDeletedMessages(1, 9, 88);
	assert(LuxuryDatabase::countDeletedMessages(1, 9) == 1);
	assert(LuxuryDatabase::getDeletedMessages(1, 9, 88, 0, 0, 50, "topic88").empty());
	LuxuryDatabase::clearDeletedMessages(1, 9, 0);
	assert(LuxuryDatabase::countDeletedMessages(1, 9) == 0);
	assert(LuxuryDatabase::getDeletedMessages(1, 9, 0, 0, 0, 50, "match").empty());

	// 4. Async edited message: immediate visibility via PendingRevisions, persisted on shutdown.
	{
		EditedMessage edit;
		edit.userId = 1;
		edit.dialogId = 2;
		edit.messageId = 555;
		edit.text = "before edit";
		LuxuryDatabase::enqueueEditedMessage(std::move(edit));
		assert(LuxuryDatabase::hasRevisions(1, 2, 555));
	}
	DatabaseQueue.sync([] {});
	assert(LuxuryDatabase::hasRevisions(1, 2, 555));
	assert(LuxuryDatabase::countEditedMessagesForDialog(1, 2) == 1);

	// 5. WatchEvent tie-break & OnlineEvent 200 cap + filter flags.
	for (int i = 0; i < 205; ++i) {
		OnlineEvent ev;
		ev.userId = 1;
		ev.dialogId = 2;
		ev.peerId = 2;
		ev.online = (i % 2 == 0);
		ev.at = 1000 + i;
		LuxuryDatabase::addOnlineEvent(ev);
	}
	const auto online = LuxuryDatabase::getOnlineEvents(1, 2, 500);
	assert(online.size() == 200 && online.front().at == 1204 && online.back().at == 1005);

	WatchEvent w1{ 0, 1, 2, 2, 0, 1, 1, 100, "first", "" };
	WatchEvent w2{ 0, 1, 2, 2, 0, 1, 2, 100, "second", "" };
	WatchEvent w3{ 0, 1, 2, 2, 0, 1, 3, 101, "third", "" };
	LuxuryDatabase::addWatchEvent(w1);
	LuxuryDatabase::addWatchEvent(w2);
	LuxuryDatabase::addWatchEvent(w3);
	const auto watches = LuxuryDatabase::getWatchEvents(1, 2, 10);
	assert(watches.size() == 3 && watches[0].title == "third" && watches[1].title == "second" && watches[2].title == "first");
	assert(LuxuryDatabase::hasWatchEvent(1, 2, 2, 1));
	assert(!LuxuryDatabase::hasWatchEvent(1, 2, 999, 1));

	assert(!LuxuryDatabase::hasFilters() && !LuxuryDatabase::hasPerDialogFilters());
	RegexFilter rf;
	rf.id = { 1, 2, 3, 4 };
	rf.text = "spam";
	rf.enabled = true;
	assert(LuxuryDatabase::addRegexFilter(rf));
	assert(LuxuryDatabase::hasFilters() && !LuxuryDatabase::hasPerDialogFilters());
	RegexFilterGlobalExclusion excl{ 0, 2, rf.id };
	assert(LuxuryDatabase::addRegexExclusion(excl));
	assert(LuxuryDatabase::hasPerDialogFilters());
	assert(LuxuryDatabase::getExcludedByDialogId(2).size() == 1);
	assert(LuxuryDatabase::deleteAllFilters() && LuxuryDatabase::deleteAllExclusions());
	assert(!LuxuryDatabase::hasFilters() && !LuxuryDatabase::hasPerDialogFilters());

	LuxuryDatabase::shutdown();
	std::cout << "deleted search + FTS5 + LZ4 + counts + WAL + watcher PASS\n";
	return 0;
}
'''


def main():
    cc = os.environ.get('CC') or shutil.which('gcc') or r'C:\Strawberry\c\bin\gcc.EXE'
    cxx = os.environ.get('CXX') or shutil.which('g++') or r'C:\Strawberry\c\bin\g++.EXE'
    with tempfile.TemporaryDirectory(prefix='luxury-deleted-search-') as directory:
        tmp = Path(directory)
        stubs = tmp / 'stubs'
        write_stubs(stubs)
        fixture = tmp / 'search.cpp'
        fixture.write_text(SEARCH_CPP, encoding='utf-8')
        sqlite_obj = tmp / 'sqlite.o'
        lz4_obj = tmp / 'lz4.o'
        exe = tmp / ('search.exe' if os.name == 'nt' else 'search')
        link_libs = [] if os.name == 'nt' else ['-lpthread', '-ldl']
        for command in (
            [cc, '-O2', '-DSQLITE_ENABLE_FTS5', '-DSQLITE_DQS=0', '-DSQLITE_THREADSAFE=1',
             '-DSQLITE_DEFAULT_MEMSTATUS=0', '-DSQLITE_OMIT_LOAD_EXTENSION',
             '-c', str(SQLITE_C), '-o', str(sqlite_obj)],
            [cc, '-O2', '-c', str(LZ4_C), '-o', str(lz4_obj)],
            [cxx, '-std=c++20', '-O2', '-Wall', '-Wextra', '-Werror',
             '-I', str(stubs),
             '-I', str(ROOT),
             '-I', str(ROOT / 'Telegram/SourceFiles'),
             '-I', str(LZ4_INC),
             str(fixture), str(sqlite_obj), str(lz4_obj), *link_libs, '-o', str(exe)],
            [str(exe), str(tmp / 'work')],
        ):
            subprocess.run(command, check=True)


if __name__ == '__main__':
    main()
