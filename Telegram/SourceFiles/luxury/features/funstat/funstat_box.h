/*
This file is part of LuxuryGram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#pragma once

#include "luxury/features/funstat/funstat_types.h"

#include <optional>

class PeerData;
class UserData;

namespace Window {
class SessionController;
} // namespace Window

namespace Luxury::FunStat {

void ShowUserBox(
	not_null<Window::SessionController*> controller,
	not_null<UserData*> user,
	std::optional<UserStatsMin> initialMin = std::nullopt,
	std::optional<UserReputation> initialRep = std::nullopt);

void ShowGroupBox(
	not_null<Window::SessionController*> controller,
	not_null<PeerData*> peer);

void ShowTextSearchBox(
	not_null<Window::SessionController*> controller);

} // namespace Luxury::FunStat
