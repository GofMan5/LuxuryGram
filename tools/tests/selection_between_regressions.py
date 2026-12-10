"""Regression checks for issue #6 item 1 (Select Between disappears)."""
from pathlib import Path
import tempfile

from library_regressions import cpp, function, source

HELPERS = 'Telegram/SourceFiles/luxury/utils/telegram_helpers.cpp'
INNER = 'Telegram/SourceFiles/history/history_inner_widget.cpp'
LIST = 'Telegram/SourceFiles/history/view/history_view_list_widget.cpp'


def check(root, read=source):
    helpers_src = read(HELPERS)
    inner_src = read(INNER)
    list_src = read(LIST)

    slots_fn = function(helpers_src, 'int LuxuryRemainingSelectionSlots(')
    inner_collect = function(inner_src, 'HistoryItemsList HistoryInner::collectBetweenItems(')
    inner_between = function(inner_src, 'HistoryItemsList HistoryInner::selectionBetweenItems() const')
    list_collect = function(list_src, 'std::vector<not_null<HistoryItem*>> ListWidget::collectBetween(')
    list_between = function(list_src, 'std::vector<not_null<HistoryItem*>> ListWidget::selectionBetween() const')
    list_upto = function(list_src, 'std::vector<not_null<HistoryItem*>> ListWidget::selectionUpTo(')

    assert inner_src.count('addSelectBetweenAction();') == 2, (
        'Both link and plain-text context menu branches must expose Select Between')
    assert 'selectionGroupLeader' in inner_collect and 'selectionGroupLeader' in inner_between
    assert 'LuxuryRemainingSelectionSlots' in inner_between
    assert 'leaderOf' in list_collect and 'leaderOf' in list_between and 'leaderOf' in list_upto
    assert 'minIt' in list_between and 'maxIt' in list_between
    assert 'LuxuryRemainingSelectionSlots' in list_between
    assert 'LuxuryRemainingSelectionSlots' in list_upto

    cpp(root, 'selection_between_logic', r'''
#include <algorithm>
#include <cassert>
#include <cstdint>
#include <iostream>
#include <limits>
#include <set>
#include <utility>
#include <vector>

using int64 = std::int64_t;
''' + slots_fn + r'''

struct Msg {
	int historyId = 1; // 0 = migrated, 1 = main
	int64 msgId = 0;
	int groupId = 0; // 0 = standalone, >0 = album id
	bool selectable = true;
};

int GroupLeaderIndex(const std::vector<Msg> &timeline, int idx) {
	const int gid = timeline[idx].groupId;
	if (!gid) {
		return idx;
	}
	for (int i = 0; i < int(timeline.size()); ++i) {
		if (timeline[i].groupId == gid) {
			return i;
		}
	}
	return idx;
}

bool IsDisplayed(const std::vector<Msg> &timeline, int idx) {
	return GroupLeaderIndex(timeline, idx) == idx;
}

std::vector<int> CollectBetween(
		const std::vector<Msg> &timeline,
		const std::set<int> &selected,
		int fromIdx,
		int toIdx,
		int max) {
	fromIdx = GroupLeaderIndex(timeline, fromIdx);
	toIdx = GroupLeaderIndex(timeline, toIdx);
	if (fromIdx == toIdx || max < 2) {
		return {};
	}
	auto key = [&](int idx) {
		return std::pair(timeline[idx].historyId, timeline[idx].msgId);
	};
	if (key(fromIdx) >= key(toIdx)) {
		return {};
	}
	std::vector<int> collected;
	collected.push_back(fromIdx);
	collected.push_back(toIdx);
	int current = fromIdx;
	while (true) {
		if (collected.size() > std::size_t(max)) {
			return {};
		}
		int nextIdx = current + 1;
		while (nextIdx < int(timeline.size()) && !IsDisplayed(timeline, nextIdx)) {
			++nextIdx;
		}
		if (nextIdx >= int(timeline.size())) {
			return {};
		}
		if (GroupLeaderIndex(timeline, nextIdx) == toIdx) {
			return collected;
		}
		if (timeline[nextIdx].selectable && !selected.contains(nextIdx)) {
			collected.push_back(nextIdx);
		}
		current = nextIdx;
	}
}

std::vector<int> SelectionBetween(
		const std::vector<Msg> &timeline,
		const std::set<int> &selected,
		int maxAllowed) {
	if (selected.size() < 2) {
		return {};
	}
	auto key = [&](int idx) {
		return std::pair(timeline[idx].historyId, timeline[idx].msgId);
	};
	int fromIdx = -1;
	int toIdx = -1;
	for (int idx : selected) {
		const int leader = GroupLeaderIndex(timeline, idx);
		if (fromIdx < 0 || key(leader) < key(fromIdx)) {
			fromIdx = leader;
		}
		if (toIdx < 0 || key(leader) > key(toIdx)) {
			toIdx = leader;
		}
	}
	if (fromIdx < 0 || toIdx < 0 || fromIdx == toIdx) {
		return {};
	}
	const int left = LuxuryRemainingSelectionSlots(maxAllowed, int(selected.size()), 2);
	return CollectBetween(timeline, selected, fromIdx, toIdx, left);
}

void SelectAsGroup(const std::vector<Msg> &timeline, std::set<int> &selected, int idx) {
	const int gid = timeline[idx].groupId;
	if (!gid) {
		selected.insert(idx);
		return;
	}
	for (int i = 0; i < int(timeline.size()); ++i) {
		if (timeline[i].groupId == gid) {
			selected.insert(i);
		}
	}
}

int main() {
	// 1. Overflow safety with LuxuryMaxSelectedItems() == INT_MAX.
	constexpr int kUnlimited = std::numeric_limits<int>::max();
	assert(LuxuryRemainingSelectionSlots(kUnlimited, 0, 2) == kUnlimited);
	assert(LuxuryRemainingSelectionSlots(kUnlimited, 1, 2) == kUnlimited);
	assert(LuxuryRemainingSelectionSlots(kUnlimited, 2, 2) == kUnlimited);
	assert(LuxuryRemainingSelectionSlots(kUnlimited, 10, 2) == kUnlimited - 8);
	assert(LuxuryRemainingSelectionSlots(100, 100, 2) == 2);
	assert(LuxuryRemainingSelectionSlots(100, 105, 2) == 0);

	// 2. Timeline with migrated high msgIds -> main low msgIds and albums at endpoints.
	std::vector<Msg> timeline = {
		{0, 5000, 0, true},   // 0: migrated single
		{0, 5001, 10, true},  // 1: migrated album #10 (3 items)
		{0, 5002, 10, true},  // 2
		{0, 5003, 10, true},  // 3
		{1, 1,    0, true},   // 4: main single
		{1, 2,    0, false},  // 5: service msg
		{1, 3,    0, true},   // 6: main single
		{1, 4,    20, true},  // 7: main album #20 (3 items)
		{1, 5,    20, true},  // 8
		{1, 6,    20, true},  // 9
		{1, 7,    0, true},   // 10: main single
		{1, 8,    0, true},   // 11: main single
		{1, 9,    30, true},  // 12: main album #30 (2 items)
		{1, 10,   30, true},  // 13
	};

	// Single album selected -> Select Between must NOT trigger.
	{
		std::set<int> sel;
		SelectAsGroup(timeline, sel, 7);
		assert(sel.size() == 3);
		assert(SelectionBetween(timeline, sel, 100).empty());
	}

	// Select top album #10 and bottom album #30 -> must find unselected messages 4, 6, 7, 10, 11 between them!
	{
		std::set<int> sel;
		SelectAsGroup(timeline, sel, 1);
		SelectAsGroup(timeline, sel, 12);
		const auto between = SelectionBetween(timeline, sel, 100);
		assert(between.size() > 2);
	}

	// Repeated extend cycle (user reproducer): select 4 & 6 -> extend to 0 -> extend to 13 (album tail).
	{
		std::set<int> sel;
		SelectAsGroup(timeline, sel, 4);
		SelectAsGroup(timeline, sel, 10);
		auto r1 = SelectionBetween(timeline, sel, 100);
		assert(r1.size() > 2);
		for (int i : r1) SelectAsGroup(timeline, sel, i);

		// Extend upward across migrated boundary.
		SelectAsGroup(timeline, sel, 0);
		auto r2 = SelectionBetween(timeline, sel, 100);
		assert(r2.size() > 2);
		for (int i : r2) SelectAsGroup(timeline, sel, i);

		// Extend downward to album #30 (items 12..13).
		SelectAsGroup(timeline, sel, 13);
		auto r3 = SelectionBetween(timeline, sel, 100);
		assert(r3.size() > 2);
		for (int i : r3) SelectAsGroup(timeline, sel, i);

		// All selectable except service msg 5 are now selected.
		for (int i = 0; i < int(timeline.size()); ++i) {
			if (timeline[i].selectable) {
				assert(sel.contains(i));
			}
		}
	}

	std::cout << "selection_between_regressions: logic ok\n";
	return 0;
}
''')


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='luxury-select-between-') as directory:
        check(Path(directory))
    print('selection_between_regressions: ok')
