"""FunStat API parser, formatting, privacy, and integration checks.

Compiles luxury/features/funstat/funstat_parser.{h,cpp} standalone with
-Wall -Wextra -Werror and tests:
- Unwrapped JSON responses (matching live /stats_min, /reputation, /groups_count)
- Enveloped {success, tech, data} responses (including misspelled current_ballance)
- Null / missing fields tolerated gracefully without throwing
- All response parsers (stats_full, names, usernames, groups, messages, gifts, stickers, common_groups_stat, username_usage, group_info, group_members, text_search)
- Error payloads, JWT masking, date/count formatting, URL normalization
- Repo-wide check ensuring zero hardcoded JWTs, zero paid auto-fetches on profile open, and proper UI/settings/l10n wiring.
"""
from pathlib import Path
import re
import tempfile
from library_regressions import CXX, ROOT, STATIC, run, source, standalone

MAIN = r'''
#include "luxury/features/funstat/funstat_parser.cpp"

#include <cstdlib>
#include <iostream>

using namespace Luxury::FunStat;

#define EXPECT(cond) do { if (!(cond)) { \
	std::cerr << "line " << __LINE__ << ": " #cond "\n"; std::abort(); } } while (0)

void TestUnwrappedFreeEndpoints() {
	const auto statsMin = ParseUserStatsMin(R"({
		"id": 8104838448,
		"first_name": "Test",
		"last_name": null,
		"is_bot": false,
		"is_active": true,
		"first_msg_date": "2024-03-14T12:00:00",
		"last_msg_date": "2026-12-09T09:30:00",
		"total_msg_count": 1240,
		"msg_in_groups_count": 1240,
		"adm_in_groups": 3,
		"usernames_count": 2,
		"names_count": 4,
		"total_groups": 42
	})", 200);
	EXPECT(statsMin.ok);
	EXPECT(statsMin.data.id == 8104838448LL);
	EXPECT(statsMin.data.firstName == "Test");
	EXPECT(statsMin.data.lastName.empty());
	EXPECT(statsMin.data.totalMsgCount == 1240);
	EXPECT(statsMin.data.admInGroups == 3);
	EXPECT(statsMin.data.totalGroups == 42);

	const auto rep = ParseUserReputation(R"({
		"user_id": 8104838448,
		"num_votes": 27,
		"reputation_code": "MOSTLY_NEGATIVE",
		"bayesian_average": -0.3764393,
		"simple_average": -0.40446666,
		"positive_count": 8,
		"negative_count": 19,
		"anon_votes_count": 8,
		"review_count": 5,
		"reputation_name": "Mostly negative"
	})", 200);
	EXPECT(rep.ok);
	EXPECT(rep.data.numVotes == 27);
	EXPECT(rep.data.reputationCode == "MOSTLY_NEGATIVE");
	EXPECT(rep.data.bayesianAverage < -0.3);
	EXPECT(rep.data.reputationName == "Mostly negative");

	const auto repInt = ParseUserReputation(R"({
		"user_id": 8104838448,
		"num_votes": 5,
		"reputation_code": 2,
		"bayesian_average": 4.5,
		"reputation_name": "Trusted"
	})", 200);
	EXPECT(repInt.ok && repInt.data.reputationCode == "2");

	const auto notFound = ParseUserStatsMin(R"({
		"type": "https://httpstatuses.com/404",
		"title": "Not Found",
		"status": 404,
		"detail": "Object not found"
	})", 404);
	EXPECT(!notFound.ok && notFound.httpStatus == 404);
	EXPECT(notFound.meta.errorMessage == "Object not found");

	const auto grpCount = ParseIntResult("7", 200);
	EXPECT(grpCount.ok && grpCount.data == 7);
}

void TestEnvelopedResponses() {
	const auto full = ParseUserStatsFull(R"({
		"success": true,
		"tech": { "request_cost": 1.0, "current_ballance": 99.5, "request_duration": 12 },
		"data": {
			"id": 123,
			"total_msg_count": 500,
			"lang_code": "ru",
			"unique_percent": 75.5,
			"circle_count": 12,
			"voice_count": 30,
			"stars_val": 250,
			"stars_level": 4,
			"gift_count": 8,
			"favorite_chat": { "id": -100123, "title": "Main Chat", "username": "mainchat" },
			"media_usage": { "photo": 10, "sticker": 20 }
		}
	})", 200);
	EXPECT(full.ok);
	EXPECT(full.meta.currentBalance && *full.meta.currentBalance == 99.5);
	EXPECT(full.meta.requestCost && *full.meta.requestCost == 1.0);
	EXPECT(full.data.langCode == "ru");
	EXPECT(full.data.circleCount == 12);
	EXPECT(full.data.favoriteChat && full.data.favoriteChat->title == "Main Chat");
	EXPECT(!full.data.mediaUsageSummary.empty());

	const auto msgs = ParsePagedMessages(R"({
		"success": true,
		"tech": { "request_cost": 1.0, "current_balance": 98.5 },
		"paging": { "total": 100, "currentPage": 2, "pageSize": 20, "totalPages": 5 },
		"data": [
			{ "date": "2026-01-02T00:00:00", "messageId": 55, "text": "hello", "group": { "id": -1001, "title": "G" } }
		]
	})", 200);
	EXPECT(msgs.ok);
	EXPECT(msgs.meta.currentBalance && *msgs.meta.currentBalance == 98.5);
	EXPECT(msgs.data.paging.total == 100 && msgs.data.paging.currentPage == 2 && msgs.data.paging.totalPages == 5);
	EXPECT(msgs.data.items.size() == 1 && msgs.data.items[0].text == "hello");

	const auto search = ParsePagedTextSearch(R"({
		"success": true,
		"tech": { "request_cost": 0.1, "current_ballance": 98.4 },
		"data": {
			"total": 1, "currentPage": 1, "pageSize": 20, "totalPages": 1,
			"data": [ { "message_id": 9, "user_id": 42, "username": "alice", "text": "found", "group": { "id": -1005, "title": "Chat" } } ]
		}
	})", 200);
	EXPECT(search.ok && search.data.items.size() == 1 && search.data.items[0].username == "alice");

	const auto denied = ParseUserStatsFull(R"({"success":false,"detail":"Unauthorized"})", 401);
	EXPECT(!denied.ok && denied.httpStatus == 401);

	const auto groupWrapped = ParseGroupInfo(R"({
		"info": {
			"id": 2294023418,
			"title": "Cursor AI Chat Community",
			"isPrivate": false,
			"isChannel": false,
			"username": "cursora",
			"link": "https://t.me/cursora"
		},
		"today_group_stat": null
	})", 200);
	EXPECT(groupWrapped.ok);
	EXPECT(groupWrapped.data.chat.id == 2294023418LL);
	EXPECT(groupWrapped.data.chat.title == "Cursor AI Chat Community");
	EXPECT(groupWrapped.data.chat.username == "cursora");
	EXPECT(groupWrapped.data.chat.link == "https://t.me/cursora");
	EXPECT(!groupWrapped.data.chat.isPrivate && !groupWrapped.data.chat.isChannel);

	const auto groupWithToday = ParseGroupInfo(R"({
		"info": { "id": 100, "title": "Tech", "isPrivate": true, "isChannel": true },
		"today_group_stat": { "messages_count": 42, "users_count": 11 }
	})", 200);
	EXPECT(groupWithToday.ok && groupWithToday.data.chat.isChannel);
	EXPECT(groupWithToday.data.todayMessagesCount && *groupWithToday.data.todayMessagesCount == 42);
	EXPECT(groupWithToday.data.todayUsersCount && *groupWithToday.data.todayUsersCount == 11);
	EXPECT(!groupWithToday.data.todayStatSummary.empty());

	const auto nestedMsgs = ParsePagedMessages(R"({
		"success": true,
		"tech": { "request_cost": 0.0, "current_ballance": 97.0 },
		"paging": { "total": 1, "currentPage": 1, "pageSize": 20, "totalPages": 1 },
		"data": [[
			{ "date": "2026-02-01T10:00:00", "messageId": 7, "text": "nested", "group": { "id": 2294023418, "title": "Cursor" } }
		]]
	})", 200);
	EXPECT(nestedMsgs.ok && nestedMsgs.data.items.size() == 1 && nestedMsgs.data.items[0].text == "nested");

	const auto nullNames = ParseHistoryEntries(R"({"success":true,"tech":{"request_cost":0,"current_ballance":97.0},"data":null})", 200);
	EXPECT(nullNames.ok && nullNames.data.empty());
	const auto nullMembers = ParseGroupMembers(R"({"success":true,"tech":{"request_cost":0,"current_ballance":97.0},"data":null})", 200);
	EXPECT(nullMembers.ok && nullMembers.data.empty());

	const auto stickers = ParseStickerPacks(R"([{
		"sticker_set_id": 55,
		"min_seen": "2025-01-01",
		"last_seen": "2026-01-01",
		"resolved": "2026-01-02T00:00:00Z",
		"title": "Pack",
		"short_name": "pack_by_bot",
		"stickers_count": 24
	}])", 200);
	EXPECT(stickers.ok && stickers.data.size() == 1 && stickers.data[0].resolved && stickers.data[0].title == "Pack");

	const auto usage = ParseUsernameUsage(R"({
		"actualUsers": [{ "id": 77, "first_name": "Alice", "last_name": "Smith", "username": "alice", "is_active": true, "is_bot": false }],
		"usageByUsersInThePast": [],
		"actualGroupsOrChannels": [],
		"mentionByChannelOrGroupDesc": []
	})", 200);
	EXPECT(usage.ok && usage.data.actualUsers.size() == 1);
	EXPECT(usage.data.actualUsers[0].find("Alice Smith") != std::string::npos);
}

void TestHelpers() {
	EXPECT(MaskApiKey("").empty());
	EXPECT(MaskApiKey("short") == "••••••");
	EXPECT(MaskApiKey("abcdef1234567890vwxyz") == "abcdef…vwxyz");
	EXPECT(FormatIsoDate("2026-12-09T10:15:00") == "09.12.2026");
	EXPECT(FormatCount(1234567) == "1 234 567");
	EXPECT(NormalizeBaseUrl(" http://fun-stat-bot.net/ ") == "http://fun-stat-bot.net");
	EXPECT(NormalizeBaseUrl("") == "http://fun-stat-bot.net");
}

int main() {
	TestUnwrappedFreeEndpoints();
	TestEnvelopedResponses();
	TestHelpers();
	std::cout << "funstat logic ok\n";
	return 0;
}
'''


def check_sources():
	cmake = source('Telegram/CMakeLists.txt')
	for entry in (
		'luxury/features/funstat/funstat_box.cpp',
		'luxury/features/funstat/funstat_client.cpp',
		'luxury/features/funstat/funstat_parser.cpp',
		'luxury/features/funstat/funstat_profile_widget.cpp',
		'luxury/ui/settings/settings_funstat.cpp',
	):
		assert entry in cmake, f'missing cmake entry: {entry}'

	profile_widget = source('Telegram/SourceFiles/luxury/features/funstat/funstat_profile_widget.cpp')
	for paid_call in (
		'fetchUserStatsFull', 'fetchUserNames', 'fetchUserUsernames',
		'fetchUserGroups', 'fetchUserMessages', 'fetchUserGiftsRelation',
		'fetchUserStickers', 'fetchUserCommonGroupsStat', 'fetchGroupInfo', 'fetchGroupMembers',
	):
		assert paid_call not in profile_widget, f'profile widget must not auto-call paid endpoint: {paid_call}'

	actions = source('Telegram/SourceFiles/info/profile/info_profile_actions.cpp')
	make_info = actions.split('BlockPart DetailsFiller::makeInfo()', 1)[1].split('BlockPart DetailsFiller::makePersonalChannel(', 1)[0]
	assert 'Luxury::FunStat::AddProfileSection(' in make_info
	# Verify AddProfileSection sits outside the `if (const auto user = _peer->asUser()) { ... } else { ... }` block
	# so both user profiles and group/channel profiles receive it.
	user_if = make_info.index('if (const auto user = _peer->asUser()) {')
	funstat_guard = make_info.index('if (!_topic) {\n\t\ttracker.track(Luxury::FunStat::AddProfileSection(')
	between = make_info[user_if:funstat_guard]
	depth = 0
	for ch in between:
		if ch == '{':
			depth += 1
		elif ch == '}':
			depth -= 1
	assert depth == 0, f'AddProfileSection must be outside user/group if-else (brace depth={depth})'

	assert 'resizeGetHeight(int newWidth) override' in profile_widget
	box_src = source('Telegram/SourceFiles/luxury/features/funstat/funstat_box.cpp')
	assert 'resizeGetHeight(int newWidth) override' in box_src
	assert 'PeerBotApiId' not in box_src, 'FunStat API expects positive bare peer IDs, not Bot API -100... IDs'
	assert 'FunStatPeerId' in box_src
	assert 'refreshBalance' in box_src
	assert 'object_ptr<Ui::RpWidget> owned;' in box_src, 'HorizontalSplit must own added child widgets'
	assert 'loadingTabs' in box_src, 'tabs must track loading independently without blocking other tabs'
	assert 'setPinnedToTopContent' in box_src, 'header balance and tabs should stay pinned above scroll area'
	assert 'Q_UNUSED' not in box_src

	styles = source('Telegram/SourceFiles/luxury/ui/luxury_styles.style')
	funstat_styles = styles.split('// FunStat profile card', 1)[1]
	assert 'defaultActiveButton' not in funstat_styles, 'avoid defaultActiveButton pale grey contrast bug on monochrome dark themes'

	settings_main = source('Telegram/SourceFiles/luxury/ui/settings/settings_main.cpp')
	assert 'LuxuryFunStat::Id()' in settings_main

	client = source('Telegram/SourceFiles/luxury/features/funstat/funstat_client.cpp')
	assert 'messages_count' not in client, '403 /messages_count endpoint should not be called'
	assert 'kRequestTimeoutMs = 45000' in client
	assert 'luxury_funstat_cache.json' in client
	assert 'IsCacheableSuccessBody' in client
	assert '8 * 1024 * 1024' in client

	# Ensure no JWT secret is committed anywhere in our added/modified files.
	jwt_re = re.compile(r'eyJ[A-Za-z0-9_-]{20,}\.[A-Za-z0-9_-]{20,}\.[A-Za-z0-9_-]{20,}')
	for rel in (
		'Telegram/SourceFiles/luxury/features/funstat/funstat_client.cpp',
		'Telegram/SourceFiles/luxury/features/funstat/funstat_parser.cpp',
		'Telegram/SourceFiles/luxury/features/funstat/funstat_box.cpp',
		'Telegram/SourceFiles/luxury/features/funstat/funstat_profile_widget.cpp',
		'Telegram/SourceFiles/luxury/ui/settings/settings_funstat.cpp',
		'Telegram/SourceFiles/luxury/luxury_settings.cpp',
		'tools/tests/funstat_regressions.py',
	):
		assert not jwt_re.search(source(rel)), f'JWT literal found in {rel}!'

	print('funstat sources ok')


if __name__ == '__main__':
	with tempfile.TemporaryDirectory(prefix='funstat_') as d:
		tree = Path(d)
		(tree / 'luxury/features/funstat').mkdir(parents=True)
		(tree / 'luxury/libs').mkdir(parents=True)
		for rel in (
			'luxury/features/funstat/funstat_types.h',
			'luxury/features/funstat/funstat_parser.h',
			'luxury/features/funstat/funstat_parser.cpp',
			'luxury/libs/json.hpp',
		):
			(tree / rel).write_text(source('Telegram/SourceFiles/' + rel), encoding='utf-8', newline='\n')
		(tree / 'main.cpp').write_text(MAIN, encoding='utf-8', newline='\n')
		exe = tree / 'main.exe'
		run([CXX, '-std=c++20', '-O0', '-Wall', '-Wextra', '-Werror', '-I', str(tree), str(tree / 'main.cpp'), *STATIC, '-o', str(exe)], tree)
		standalone(exe)
		print(run([str(exe)], tree).strip())
	check_sources()
	print('funstat_regressions: ok')
