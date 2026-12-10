/*
This file is part of LuxuryGram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#pragma once

class PeerData;

namespace Ui {
template <typename Widget>
class SlideWrap;
class VerticalLayout;
} // namespace Ui

namespace Window {
class SessionController;
} // namespace Window

namespace Luxury::FunStat {

// Mounts a reactive FunStat summary card into the profile details container.
// Hidden (0px, no network calls) unless FunStat is enabled AND a key is set.
not_null<Ui::SlideWrap<Ui::VerticalLayout>*> AddProfileSection(
	not_null<Ui::VerticalLayout*> container,
	not_null<Window::SessionController*> controller,
	not_null<PeerData*> peer);

} // namespace Luxury::FunStat
