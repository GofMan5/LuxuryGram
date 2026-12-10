// This is the source code of LuxuryGram Desktop.
//
// Copyright @Radolyn, 2026
#pragma once

#include "settings/settings_common_session.h"

namespace Settings {

class LuxuryFunStat : public Section<LuxuryFunStat> {
public:
	LuxuryFunStat(
		QWidget *parent,
		not_null<Window::SessionController*> controller);

	[[nodiscard]] rpl::producer<QString> title() override;

private:
	void setupContent();

};

} // namespace Settings
