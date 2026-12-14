/*
This file is part of LuxuryGram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#include "luxury/features/funstat/funstat_parser.h"

#include "luxury/libs/json.hpp"

#include <cmath>
#include <cstdio>
#include <initializer_list>

namespace Luxury::FunStat {
namespace {

using json = nlohmann::json;

[[nodiscard]] std::string ReadString(
		const json &obj,
		std::string_view key,
		std::string_view fallback = {}) {
	if (!obj.is_object()) {
		return std::string(fallback);
	}
	const auto it = obj.find(std::string(key));
	if (it == obj.end() || it->is_null()) {
		return std::string(fallback);
	}
	if (it->is_string()) {
		return it->get<std::string>();
	}
	if (it->is_number_integer()) {
		return std::to_string(it->get<int64_t>());
	}
	if (it->is_number_float()) {
		return it->dump();
	}
	return std::string(fallback);
}

[[nodiscard]] int64_t ReadInt(
		const json &obj,
		std::string_view key,
		int64_t fallback = 0) {
	if (!obj.is_object()) {
		return fallback;
	}
	const auto it = obj.find(std::string(key));
	if (it == obj.end() || it->is_null()) {
		return fallback;
	}
	if (it->is_number_integer()) {
		return it->get<int64_t>();
	}
	if (it->is_number_float()) {
		return int64_t(std::llround(it->get<double>()));
	}
	return fallback;
}

[[nodiscard]] std::optional<int64_t> ReadOptInt(
		const json &obj,
		std::string_view key) {
	if (!obj.is_object()) {
		return std::nullopt;
	}
	const auto it = obj.find(std::string(key));
	if (it == obj.end() || it->is_null()) {
		return std::nullopt;
	}
	if (it->is_number_integer()) {
		return it->get<int64_t>();
	}
	if (it->is_number_float()) {
		return int64_t(std::llround(it->get<double>()));
	}
	return std::nullopt;
}

[[nodiscard]] double ReadDouble(
		const json &obj,
		std::string_view key,
		double fallback = 0.0) {
	if (!obj.is_object()) {
		return fallback;
	}
	const auto it = obj.find(std::string(key));
	if (it == obj.end() || it->is_null()) {
		return fallback;
	}
	if (it->is_number()) {
		return it->get<double>();
	}
	return fallback;
}

[[nodiscard]] std::optional<double> ReadOptDouble(
		const json &obj,
		std::string_view key) {
	if (!obj.is_object()) {
		return std::nullopt;
	}
	const auto it = obj.find(std::string(key));
	if (it == obj.end() || it->is_null() || !it->is_number()) {
		return std::nullopt;
	}
	return it->get<double>();
}

[[nodiscard]] bool ReadBool(
		const json &obj,
		std::string_view key,
		bool fallback = false) {
	if (!obj.is_object()) {
		return fallback;
	}
	const auto it = obj.find(std::string(key));
	if (it == obj.end() || it->is_null()) {
		return fallback;
	}
	if (it->is_boolean()) {
		return it->get<bool>();
	}
	return fallback;
}

[[nodiscard]] ChatRef ParseChatRef(const json &obj) {
	ChatRef out;
	if (!obj.is_object()) {
		return out;
	}
	out.id = ReadInt(obj, "id");
	out.title = ReadString(obj, "title");
	out.username = ReadString(obj, "username");
	out.link = ReadString(obj, "link");
	out.isPrivate = ReadBool(obj, "isPrivate");
	out.isChannel = ReadBool(obj, "isChannel");
	return out;
}

[[nodiscard]] PagingInfo ParsePaging(const json &obj, int fallbackSize) {
	PagingInfo out;
	out.pageSize = fallbackSize > 0 ? fallbackSize : 20;
	if (!obj.is_object()) {
		return out;
	}
	out.total = ReadInt(obj, "total");
	out.currentPage = int(ReadInt(obj, "currentPage", 1));
	out.pageSize = int(ReadInt(obj, "pageSize", out.pageSize));
	out.totalPages = int(ReadInt(obj, "totalPages", 1));
	return out;
}

[[nodiscard]] std::vector<std::string> ReadStringListFlexible(const json &val) {
	std::vector<std::string> out;
	if (!val.is_array()) {
		return out;
	}
	for (const auto &item : val) {
		if (item.is_string()) {
			out.push_back(item.get<std::string>());
		} else if (item.is_object()) {
			const auto uname = ReadString(item, "username");
			const auto title = ReadString(item, "title");
			const auto first = ReadString(item, "first_name");
			const auto last = ReadString(item, "last_name");
			const auto fullName = [&]() -> std::string {
				if (!first.empty() && !last.empty()) {
					return first + " " + last;
				}
				return !first.empty() ? first : last;
			}();
			const auto name = !fullName.empty()
				? fullName
				: ReadString(item, "name");
			const auto id = ReadOptInt(item, "id");
			std::string line;
			if (!title.empty()) {
				line = title;
				if (!uname.empty()) {
					line += " (@" + uname + ")";
				}
			} else if (!name.empty()) {
				line = name;
				if (!uname.empty()) {
					line += " (@" + uname + ")";
				}
			} else if (!uname.empty()) {
				line = "@" + uname;
			}
			if (id && *id != 0) {
				if (!line.empty()) {
					line += " [ID " + std::to_string(*id) + "]";
				} else {
					line = "ID " + std::to_string(*id);
				}
			}
			out.push_back(!line.empty() ? std::move(line) : item.dump());
		}
	}
	return out;
}

struct Unwrapped {
	bool ok = false;
	ApiMeta meta;
	json root;
	json payload;
};

[[nodiscard]] Unwrapped UnwrapResponse(
		std::string_view jsonText,
		int httpStatus) {
	Unwrapped out;
	json parsed;
	try {
		parsed = json::parse(jsonText.begin(), jsonText.end());
	} catch (const std::exception &ex) {
		out.meta.success = false;
		out.meta.errorMessage = ex.what();
		return out;
	}
	out.root = parsed;

	if (parsed.is_object()) {
		const auto hasSuccess = parsed.contains("success");
		const auto hasData = parsed.contains("data");
		const auto hasTech = parsed.contains("tech");
		if (hasTech && parsed["tech"].is_object()) {
			const auto &tech = parsed["tech"];
			out.meta.requestCost = ReadOptDouble(tech, "request_cost");
			out.meta.currentBalance = ReadOptDouble(tech, "current_ballance");
			if (!out.meta.currentBalance) {
				out.meta.currentBalance = ReadOptDouble(tech, "current_balance");
			}
		}
		if (hasSuccess || (hasData && hasTech)) {
			out.meta.hasEnvelope = true;
			out.meta.success = ReadBool(parsed, "success", httpStatus >= 200 && httpStatus < 300);
			if (!out.meta.success) {
				out.meta.errorMessage = ReadString(parsed, "detail");
				if (out.meta.errorMessage.empty()) {
					out.meta.errorMessage = ReadString(parsed, "title");
				}
				if (out.meta.errorMessage.empty()) {
					out.meta.errorMessage = ReadString(parsed, "error");
				}
				if (out.meta.errorMessage.empty() && hasData && parsed["data"].is_string()) {
					out.meta.errorMessage = parsed["data"].get<std::string>();
				}
				out.payload = json();
				out.ok = false;
				return out;
			}
			out.payload = hasData ? parsed["data"] : parsed;
			out.ok = (httpStatus >= 200 && httpStatus < 300);
			return out;
		}
		if (httpStatus >= 400) {
			out.meta.success = false;
			out.meta.errorMessage = ReadString(parsed, "detail");
			if (out.meta.errorMessage.empty()) {
				out.meta.errorMessage = ReadString(parsed, "title");
			}
			if (out.meta.errorMessage.empty()) {
				out.meta.errorMessage = ReadString(parsed, "message");
			}
			out.ok = false;
			return out;
		}
	}

	if (httpStatus >= 200 && httpStatus < 300) {
		out.meta.success = true;
		out.payload = parsed;
		out.ok = true;
	} else {
		out.meta.success = false;
		out.ok = false;
	}
	return out;
}

[[nodiscard]] UserStatsMin ParseStatsMinObject(const json &obj) {
	UserStatsMin out;
	if (!obj.is_object()) {
		return out;
	}
	out.id = ReadInt(obj, "id");
	out.firstName = ReadString(obj, "first_name");
	out.lastName = ReadString(obj, "last_name");
	out.isBot = ReadBool(obj, "is_bot");
	out.isActive = ReadBool(obj, "is_active");
	out.firstMsgDate = ReadString(obj, "first_msg_date");
	out.lastMsgDate = ReadString(obj, "last_msg_date");
	out.totalMsgCount = ReadInt(obj, "total_msg_count");
	out.msgInGroupsCount = ReadInt(obj, "msg_in_groups_count");
	out.admInGroups = ReadInt(obj, "adm_in_groups");
	out.usernamesCount = ReadInt(obj, "usernames_count");
	out.namesCount = ReadInt(obj, "names_count");
	out.totalGroups = ReadInt(obj, "total_groups");
	return out;
}

} // namespace

ApiResult<UserStatsMin> ParseUserStatsMin(
		std::string_view jsonText,
		int httpStatus) {
	ApiResult<UserStatsMin> res;
	res.httpStatus = httpStatus;
	const auto u = UnwrapResponse(jsonText, httpStatus);
	res.meta = u.meta;
	if (!u.ok || !u.payload.is_object()) {
		return res;
	}
	res.data = ParseStatsMinObject(u.payload);
	res.ok = (res.data.id != 0 || res.data.totalMsgCount > 0 || res.data.totalGroups > 0 || !res.data.firstName.empty());
	return res;
}

ApiResult<UserReputation> ParseUserReputation(
		std::string_view jsonText,
		int httpStatus) {
	ApiResult<UserReputation> res;
	res.httpStatus = httpStatus;
	const auto u = UnwrapResponse(jsonText, httpStatus);
	res.meta = u.meta;
	if (!u.ok || !u.payload.is_object()) {
		return res;
	}
	const auto &o = u.payload;
	res.data.userId = ReadInt(o, "user_id");
	res.data.numVotes = ReadInt(o, "num_votes");
	res.data.reputationCode = ReadString(o, "reputation_code");
	res.data.bayesianAverage = ReadDouble(o, "bayesian_average");
	res.data.simpleAverage = ReadDouble(o, "simple_average");
	res.data.positiveCount = ReadInt(o, "positive_count");
	res.data.negativeCount = ReadInt(o, "negative_count");
	res.data.anonVotesCount = ReadInt(o, "anon_votes_count");
	res.data.reviewCount = ReadInt(o, "review_count");
	res.data.firstTime = ReadString(o, "first_time");
	res.data.lastTime = ReadString(o, "last_time");
	res.data.reputationName = ReadString(o, "reputation_name");
	res.ok = true;
	return res;
}

ApiResult<int64_t> ParseIntResult(
		std::string_view jsonText,
		int httpStatus) {
	ApiResult<int64_t> res;
	res.httpStatus = httpStatus;
	const auto u = UnwrapResponse(jsonText, httpStatus);
	res.meta = u.meta;
	if (!u.ok) {
		return res;
	}
	if (u.payload.is_number_integer()) {
		res.data = u.payload.get<int64_t>();
		res.ok = true;
	} else if (u.payload.is_number_float()) {
		res.data = int64_t(std::llround(u.payload.get<double>()));
		res.ok = true;
	}
	return res;
}

ApiResult<UserStatsFull> ParseUserStatsFull(
		std::string_view jsonText,
		int httpStatus) {
	ApiResult<UserStatsFull> res;
	res.httpStatus = httpStatus;
	const auto u = UnwrapResponse(jsonText, httpStatus);
	res.meta = u.meta;
	if (!u.ok || !u.payload.is_object()) {
		return res;
	}
	const auto &o = u.payload;
	res.data.min = ParseStatsMinObject(o);
	res.data.isCyrillicPrimary = ReadBool(o, "is_cyrillic_primary");
	res.data.langCode = ReadString(o, "lang_code");
	res.data.uniquePercent = ReadDouble(o, "unique_percent");
	res.data.circleCount = ReadInt(o, "circle_count");
	res.data.voiceCount = ReadInt(o, "voice_count");
	res.data.replyPercent = ReadDouble(o, "reply_percent");
	res.data.mediaPercent = ReadDouble(o, "media_percent");
	res.data.linkPercent = ReadDouble(o, "link_percent");
	if (o.contains("favorite_chat") && o["favorite_chat"].is_object()) {
		res.data.favoriteChat = ParseChatRef(o["favorite_chat"]);
	}
	if (o.contains("media_usage") && !o["media_usage"].is_null()) {
		const auto &mu = o["media_usage"];
		if (mu.is_string()) {
			res.data.mediaUsageSummary = mu.get<std::string>();
		} else if (mu.is_object()) {
			std::string joined;
			for (const auto &[k, v] : mu.items()) {
				if (!joined.empty()) {
					joined += ", ";
				}
				joined += k + ": " + (v.is_string() ? v.get<std::string>() : v.dump());
			}
			res.data.mediaUsageSummary = joined;
		} else {
			res.data.mediaUsageSummary = mu.dump();
		}
	}
	res.data.starsVal = ReadDouble(o, "stars_val");
	res.data.starsLevel = int(ReadInt(o, "stars_level"));
	res.data.personalChannelId = ReadInt(o, "personal_channel_id");
	res.data.giftCount = ReadInt(o, "gift_count");
	res.data.birthDay = int(ReadInt(o, "birth_day"));
	res.data.birthMonth = int(ReadInt(o, "birth_month"));
	res.data.birthYear = int(ReadInt(o, "birth_year"));
	res.data.about = ReadString(o, "about");
	res.ok = true;
	return res;
}

ApiResult<std::vector<HistoryEntry>> ParseHistoryEntries(
		std::string_view jsonText,
		int httpStatus) {
	ApiResult<std::vector<HistoryEntry>> res;
	res.httpStatus = httpStatus;
	const auto u = UnwrapResponse(jsonText, httpStatus);
	res.meta = u.meta;
	if (!u.ok) {
		return res;
	}
	if (u.payload.is_null()) {
		res.ok = true;
		return res;
	}
	if (!u.payload.is_array()) {
		return res;
	}
	for (const auto &item : u.payload) {
		if (!item.is_object()) {
			continue;
		}
		res.data.push_back(HistoryEntry{
			.value = ReadString(item, "name"),
			.dateTime = ReadString(item, "date_time"),
		});
	}
	res.ok = true;
	return res;
}

ApiResult<std::vector<UserGroupEntry>> ParseUserGroups(
		std::string_view jsonText,
		int httpStatus) {
	ApiResult<std::vector<UserGroupEntry>> res;
	res.httpStatus = httpStatus;
	const auto u = UnwrapResponse(jsonText, httpStatus);
	res.meta = u.meta;
	if (!u.ok) {
		return res;
	}
	if (u.payload.is_null()) {
		res.ok = true;
		return res;
	}
	if (!u.payload.is_array()) {
		return res;
	}
	for (const auto &item : u.payload) {
		if (!item.is_object()) {
			continue;
		}
		UserGroupEntry entry;
		if (item.contains("chat")) {
			entry.chat = ParseChatRef(item["chat"]);
		}
		entry.lastMessageId = ReadInt(item, "lastMessageId");
		entry.messagesCount = ReadInt(item, "messagesCount");
		entry.firstMessage = ReadString(item, "firstMessage");
		entry.lastMessage = ReadString(item, "lastMessage");
		entry.isAdmin = ReadBool(item, "isAdmin");
		entry.isLeft = ReadBool(item, "isLeft");
		res.data.push_back(std::move(entry));
	}
	res.ok = true;
	return res;
}

ApiResult<PagedMessages> ParsePagedMessages(
		std::string_view jsonText,
		int httpStatus) {
	ApiResult<PagedMessages> res;
	res.httpStatus = httpStatus;
	const auto u = UnwrapResponse(jsonText, httpStatus);
	res.meta = u.meta;
	if (!u.ok) {
		return res;
	}
	if (u.root.is_object() && u.root.contains("paging")) {
		res.data.paging = ParsePaging(u.root["paging"], 20);
	}
	if (u.payload.is_null()) {
		res.ok = true;
		return res;
	}
	if (!u.payload.is_array()) {
		return res;
	}
	const auto pushMessage = [&](const json &item) {
		if (!item.is_object()) {
			return;
		}
		UserMessageEntry msg;
		msg.date = ReadString(item, "date");
		msg.messageId = ReadInt(item, "messageId");
		msg.replyToMessageId = ReadInt(item, "replyToMessageId");
		msg.mediaCode = int(ReadInt(item, "mediaCode"));
		msg.mediaName = ReadString(item, "mediaName");
		msg.text = ReadString(item, "text");
		if (item.contains("group")) {
			msg.group = ParseChatRef(item["group"]);
		}
		res.data.items.push_back(std::move(msg));
	};
	for (const auto &item : u.payload) {
		if (item.is_object()) {
			pushMessage(item);
		} else if (item.is_array()) {
			// Swagger UserMsgArrayapi_answer_paged types data as [[UserMsg]].
			for (const auto &nested : item) {
				pushMessage(nested);
			}
		}
	}
	res.ok = true;
	return res;
}

ApiResult<std::vector<GiftRelationEntry>> ParseGiftRelations(
		std::string_view jsonText,
		int httpStatus) {
	ApiResult<std::vector<GiftRelationEntry>> res;
	res.httpStatus = httpStatus;
	const auto u = UnwrapResponse(jsonText, httpStatus);
	res.meta = u.meta;
	if (!u.ok) {
		return res;
	}
	if (u.payload.is_null()) {
		res.ok = true;
		return res;
	}
	if (!u.payload.is_array()) {
		return res;
	}
	for (const auto &item : u.payload) {
		if (!item.is_object()) {
			continue;
		}
		GiftRelationEntry rel;
		rel.lastGiftDate = ReadString(item, "last_gift_date");
		rel.fromUserId = ReadInt(item, "from_user_id");
		rel.fromFirstName = ReadString(item, "from_first_name");
		rel.fromLastName = ReadString(item, "from_last_name");
		rel.fromUsername = ReadString(item, "from_mainUsername");
		rel.toUserId = ReadInt(item, "to_user_id");
		rel.toFirstName = ReadString(item, "to_first_name");
		rel.toLastName = ReadString(item, "to_last_name");
		rel.toUsername = ReadString(item, "to_mainUsername");
		res.data.push_back(std::move(rel));
	}
	res.ok = true;
	return res;
}

ApiResult<std::vector<StickerPackEntry>> ParseStickerPacks(
		std::string_view jsonText,
		int httpStatus) {
	ApiResult<std::vector<StickerPackEntry>> res;
	res.httpStatus = httpStatus;
	const auto u = UnwrapResponse(jsonText, httpStatus);
	res.meta = u.meta;
	if (!u.ok) {
		return res;
	}
	if (u.payload.is_null()) {
		res.ok = true;
		return res;
	}
	if (!u.payload.is_array()) {
		return res;
	}
	for (const auto &item : u.payload) {
		if (!item.is_object()) {
			continue;
		}
		res.data.push_back(StickerPackEntry{
			.stickerSetId = ReadInt(item, "sticker_set_id"),
			.lastSeen = ReadString(item, "last_seen"),
			.minSeen = ReadString(item, "min_seen"),
			.resolved = !ReadString(item, "resolved").empty()
				|| ReadBool(item, "resolved"),
			.title = ReadString(item, "title"),
			.shortName = ReadString(item, "short_name"),
			.stickersCount = ReadInt(item, "stickers_count"),
		});
	}
	res.ok = true;
	return res;
}

ApiResult<std::vector<CommonGroupStatEntry>> ParseCommonGroupsStat(
		std::string_view jsonText,
		int httpStatus) {
	ApiResult<std::vector<CommonGroupStatEntry>> res;
	res.httpStatus = httpStatus;
	const auto u = UnwrapResponse(jsonText, httpStatus);
	res.meta = u.meta;
	if (!u.ok) {
		return res;
	}
	if (u.payload.is_null()) {
		res.ok = true;
		return res;
	}
	if (!u.payload.is_array()) {
		return res;
	}
	for (const auto &item : u.payload) {
		if (!item.is_object()) {
			continue;
		}
		res.data.push_back(CommonGroupStatEntry{
			.userId = ReadInt(item, "user_id"),
			.commonGroups = ReadInt(item, "common_groups"),
			.firstName = ReadString(item, "first_name"),
			.lastName = ReadString(item, "last_name"),
			.username = ReadString(item, "username"),
			.isUserActive = ReadBool(item, "is_user_active"),
		});
	}
	res.ok = true;
	return res;
}

ApiResult<UsernameUsageInfo> ParseUsernameUsage(
		std::string_view jsonText,
		int httpStatus) {
	ApiResult<UsernameUsageInfo> res;
	res.httpStatus = httpStatus;
	const auto u = UnwrapResponse(jsonText, httpStatus);
	res.meta = u.meta;
	if (!u.ok || !u.payload.is_object()) {
		return res;
	}
	const auto &o = u.payload;
	if (o.contains("actualUsers")) {
		res.data.actualUsers = ReadStringListFlexible(o["actualUsers"]);
	}
	if (o.contains("usageByUsersInThePast")) {
		res.data.pastUsers = ReadStringListFlexible(o["usageByUsersInThePast"]);
	}
	if (o.contains("actualGroupsOrChannels")) {
		res.data.actualGroupsOrChannels = ReadStringListFlexible(o["actualGroupsOrChannels"]);
	}
	if (o.contains("mentionByChannelOrGroupDesc")) {
		res.data.mentions = ReadStringListFlexible(o["mentionByChannelOrGroupDesc"]);
	}
	res.ok = true;
	return res;
}

ApiResult<GroupInfo> ParseGroupInfo(
		std::string_view jsonText,
		int httpStatus) {
	ApiResult<GroupInfo> res;
	res.httpStatus = httpStatus;
	const auto u = UnwrapResponse(jsonText, httpStatus);
	res.meta = u.meta;
	if (!u.ok || !u.payload.is_object()) {
		return res;
	}
	const auto &o = u.payload;
	const auto infoObj = (o.contains("info") && o["info"].is_object())
		? &o["info"]
		: &o;
	res.data.chat = ParseChatRef(*infoObj);
	const auto firstInt = [&](const json &obj, std::initializer_list<std::string_view> keys) {
		for (const auto key : keys) {
			if (const auto val = ReadOptInt(obj, key)) {
				return val;
			}
		}
		return std::optional<int64_t>();
	};
	res.data.membersCount = firstInt(*infoObj, { "members_count", "membersCount", "participants_count" });
	if (!res.data.membersCount) {
		res.data.membersCount = firstInt(o, { "members_count", "membersCount", "participants_count" });
	}
	res.data.messagesCount = firstInt(*infoObj, { "messages_count", "messagesCount", "msg_count" });
	if (!res.data.messagesCount) {
		res.data.messagesCount = firstInt(o, { "messages_count", "messagesCount", "msg_count" });
	}
	res.data.description = ReadString(*infoObj, "description");
	if (res.data.description.empty()) {
		res.data.description = ReadString(*infoObj, "about");
	}
	if (res.data.description.empty()) {
		res.data.description = ReadString(o, "description");
	}
	if (res.data.description.empty()) {
		res.data.description = ReadString(o, "about");
	}
	if (o.contains("today_group_stat") && !o["today_group_stat"].is_null()) {
		const auto &stat = o["today_group_stat"];
		if (stat.is_object()) {
			res.data.todayMessagesCount = firstInt(stat, {
				"messages_count",
				"messagesCount",
				"msg_count",
				"today_msg",
				"messages",
			});
			res.data.todayUsersCount = firstInt(stat, {
				"users_count",
				"usersCount",
				"members_count",
				"membersCount",
				"active_users",
			});
			std::string joined;
			for (const auto &[k, v] : stat.items()) {
				if (v.is_null()) {
					continue;
				}
				if (!joined.empty()) {
					joined += " • ";
				}
				joined += k + ": " + (v.is_string() ? v.get<std::string>() : v.dump());
			}
			res.data.todayStatSummary = joined;
		} else if (stat.is_string()) {
			res.data.todayStatSummary = stat.get<std::string>();
		} else {
			res.data.todayStatSummary = stat.dump();
		}
	}
	res.ok = true;
	return res;
}

ApiResult<std::vector<GroupMemberEntry>> ParseGroupMembers(
		std::string_view jsonText,
		int httpStatus) {
	ApiResult<std::vector<GroupMemberEntry>> res;
	res.httpStatus = httpStatus;
	const auto u = UnwrapResponse(jsonText, httpStatus);
	res.meta = u.meta;
	if (!u.ok) {
		return res;
	}
	if (u.payload.is_null()) {
		res.ok = true;
		return res;
	}
	if (!u.payload.is_array()) {
		return res;
	}
	for (const auto &item : u.payload) {
		if (!item.is_object()) {
			continue;
		}
		res.data.push_back(GroupMemberEntry{
			.id = ReadInt(item, "id"),
			.username = ReadString(item, "username"),
			.name = ReadString(item, "name"),
			.firstName = ReadString(item, "first_name"),
			.lastName = ReadString(item, "last_name"),
			.isAdmin = ReadBool(item, "is_admin"),
			.isActive = ReadBool(item, "is_active"),
			.todayMsg = ReadInt(item, "today_msg"),
			.hasPremium = ReadBool(item, "has_prem"),
			.hasPhoto = ReadBool(item, "has_photo"),
			.dcId = int(ReadInt(item, "dc_id")),
		});
	}
	res.ok = true;
	return res;
}

ApiResult<PagedTextSearch> ParsePagedTextSearch(
		std::string_view jsonText,
		int httpStatus) {
	ApiResult<PagedTextSearch> res;
	res.httpStatus = httpStatus;
	const auto u = UnwrapResponse(jsonText, httpStatus);
	res.meta = u.meta;
	if (!u.ok || !u.payload.is_object()) {
		return res;
	}
	const auto &o = u.payload;
	res.data.paging = ParsePaging(o, 20);
	const auto it = o.find("data");
	if (it != o.end() && it->is_array()) {
		for (const auto &item : *it) {
			if (!item.is_object()) {
				continue;
			}
			TextSearchItem entry;
			entry.messageId = ReadInt(item, "message_id");
			entry.userId = ReadInt(item, "user_id");
			entry.date = ReadString(item, "date");
			entry.name = ReadString(item, "name");
			entry.username = ReadString(item, "username");
			entry.isActive = ReadBool(item, "is_active");
			if (item.contains("group")) {
				entry.group = ParseChatRef(item["group"]);
			}
			entry.text = ReadString(item, "text");
			res.data.items.push_back(std::move(entry));
		}
	}
	res.ok = true;
	return res;
}

std::string MaskApiKey(std::string_view key) {
	if (key.empty()) {
		return {};
	}
	if (key.size() <= 12) {
		return "••••••";
	}
	return std::string(key.substr(0, 6))
		+ "…"
		+ std::string(key.substr(key.size() - 5));
}

std::string FormatIsoDate(std::string_view iso) {
	// Accepts "2024-03-14T..." or "2024-03-14" -> "14.03.2024".
	if (iso.size() < 10
		|| iso[4] != '-'
		|| iso[7] != '-') {
		return std::string(iso);
	}
	const auto year = iso.substr(0, 4);
	const auto month = iso.substr(5, 2);
	const auto day = iso.substr(8, 2);
	return std::string(day) + "." + std::string(month) + "." + std::string(year);
}

std::string FormatCount(int64_t value) {
	const auto negative = (value < 0);
	const auto absVal = negative ? uint64_t(-(value + 1)) + 1ULL : uint64_t(value);
	const auto raw = std::to_string(absVal);
	std::string out;
	out.reserve(raw.size() + raw.size() / 3 + 1);
	for (size_t i = 0; i != raw.size(); ++i) {
		if (i > 0 && ((raw.size() - i) % 3 == 0)) {
			out.push_back(' ');
		}
		out.push_back(raw[i]);
	}
	if (negative) {
		return "-" + out;
	}
	return out;
}

std::string NormalizeBaseUrl(std::string_view url) {
	while (!url.empty() && (url.front() == ' ' || url.front() == '\t')) {
		url.remove_prefix(1);
	}
	while (!url.empty() && (url.back() == ' ' || url.back() == '\t' || url.back() == '/')) {
		url.remove_suffix(1);
	}
	if (url.empty()) {
		return "http://fun-stat-bot.net";
	}
	return std::string(url);
}

} // namespace Luxury::FunStat
