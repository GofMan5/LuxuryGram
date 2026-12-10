/*
This file is part of LuxuryGram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#pragma once

#include "luxury/features/funstat/funstat_types.h"

#include <string>
#include <string_view>
#include <vector>

namespace Luxury::FunStat {

[[nodiscard]] ApiResult<UserStatsMin> ParseUserStatsMin(
	std::string_view jsonText,
	int httpStatus = 200);
[[nodiscard]] ApiResult<UserReputation> ParseUserReputation(
	std::string_view jsonText,
	int httpStatus = 200);
[[nodiscard]] ApiResult<int64_t> ParseIntResult(
	std::string_view jsonText,
	int httpStatus = 200);
[[nodiscard]] ApiResult<UserStatsFull> ParseUserStatsFull(
	std::string_view jsonText,
	int httpStatus = 200);
[[nodiscard]] ApiResult<std::vector<HistoryEntry>> ParseHistoryEntries(
	std::string_view jsonText,
	int httpStatus = 200);
[[nodiscard]] ApiResult<std::vector<UserGroupEntry>> ParseUserGroups(
	std::string_view jsonText,
	int httpStatus = 200);
[[nodiscard]] ApiResult<PagedMessages> ParsePagedMessages(
	std::string_view jsonText,
	int httpStatus = 200);
[[nodiscard]] ApiResult<std::vector<GiftRelationEntry>> ParseGiftRelations(
	std::string_view jsonText,
	int httpStatus = 200);
[[nodiscard]] ApiResult<std::vector<StickerPackEntry>> ParseStickerPacks(
	std::string_view jsonText,
	int httpStatus = 200);
[[nodiscard]] ApiResult<std::vector<CommonGroupStatEntry>> ParseCommonGroupsStat(
	std::string_view jsonText,
	int httpStatus = 200);
[[nodiscard]] ApiResult<UsernameUsageInfo> ParseUsernameUsage(
	std::string_view jsonText,
	int httpStatus = 200);
[[nodiscard]] ApiResult<GroupInfo> ParseGroupInfo(
	std::string_view jsonText,
	int httpStatus = 200);
[[nodiscard]] ApiResult<std::vector<GroupMemberEntry>> ParseGroupMembers(
	std::string_view jsonText,
	int httpStatus = 200);
[[nodiscard]] ApiResult<PagedTextSearch> ParsePagedTextSearch(
	std::string_view jsonText,
	int httpStatus = 200);

[[nodiscard]] std::string MaskApiKey(std::string_view key);
[[nodiscard]] std::string FormatIsoDate(std::string_view iso);
[[nodiscard]] std::string FormatCount(int64_t value);
[[nodiscard]] std::string NormalizeBaseUrl(std::string_view url);

} // namespace Luxury::FunStat
