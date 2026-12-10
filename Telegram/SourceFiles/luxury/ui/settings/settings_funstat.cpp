// This is the source code of LuxuryGram Desktop.
//
// Copyright @Radolyn, 2026
#include "luxury/ui/settings/settings_funstat.h"

#include "lang_auto.h"
#include "base/weak_ptr.h"
#include "luxury/features/funstat/funstat_box.h"
#include "luxury/features/funstat/funstat_client.h"
#include "luxury/features/funstat/funstat_parser.h"
#include "luxury/luxury_settings.h"
#include "luxury/ui/settings/luxury_builder.h"
#include "luxury/ui/settings/settings_main.h"
#include "settings/settings_builder.h"
#include "settings/settings_common.h"
#include "styles/style_boxes.h"
#include "styles/style_layers.h"
#include "styles/style_menu_icons.h"
#include "styles/style_settings.h"
#include "styles/style_widgets.h"
#include "ui/layers/generic_box.h"
#include "ui/vertical_list.h"
#include "ui/widgets/buttons.h"
#include "ui/widgets/fields/input_field.h"
#include "ui/wrap/vertical_layout.h"
#include "window/window_session_controller.h"

#include <QtGui/QClipboard>
#include <QtGui/QGuiApplication>

namespace Settings {

using namespace Builder;
using namespace LuxuryBuilder;

namespace {

constexpr auto kMaxApiKeyInput = 2048;
constexpr auto kMaxServerUrlInput = 256;

[[nodiscard]] QString MaskedKeyOrEmpty(const QString &key) {
	const auto trimmed = key.trimmed();
	if (trimmed.isEmpty()) {
		return tr::luxury_FunStatKeyNotSet(tr::now);
	}
	return QString::fromStdString(
		Luxury::FunStat::MaskApiKey(trimmed.toStdString()));
}

void ShowApiKeyBox(not_null<Window::SessionController*> controller) {
	controller->show(Box([=](not_null<Ui::GenericBox*> box) {
		box->setTitle(tr::luxury_FunStatApiKey());

		const auto content = box->verticalLayout();
		const auto field = content->add(
			object_ptr<Ui::InputField>(
				content,
				st::defaultInputField,
				tr::luxury_FunStatApiKeyPlaceholder(),
				LuxurySettings::getInstance().funStatApiKey()),
			st::boxRowPadding);
		field->setMaxLength(kMaxApiKeyInput);

		box->addLeftButton(tr::luxury_FunStatPasteKey(), [=] {
			if (const auto clip = QGuiApplication::clipboard()) {
				const auto text = clip->text().trimmed();
				if (!text.isEmpty()) {
					field->setText(text);
				}
			}
		});
		box->addButton(tr::lng_settings_save(), [=] {
			LuxurySettings::getInstance().setFunStatApiKey(
				field->getLastText().trimmed());
			Luxury::FunStat::Client::Instance().clearCache();
			controller->showToast(tr::lng_box_done(tr::now));
			box->closeBox();
		});
		box->addButton(tr::lng_cancel(), [=] {
			box->closeBox();
		});
		box->setFocusCallback([=] {
			field->setFocusFast();
		});
	}));
}

void ShowServerUrlBox(not_null<Window::SessionController*> controller) {
	controller->show(Box([=](not_null<Ui::GenericBox*> box) {
		box->setTitle(tr::luxury_FunStatServerUrl());

		const auto content = box->verticalLayout();
		const auto field = content->add(
			object_ptr<Ui::InputField>(
				content,
				st::defaultInputField,
				tr::luxury_FunStatServerUrl(),
				LuxurySettings::getInstance().funStatBaseUrl()),
			st::boxRowPadding);
		field->setMaxLength(kMaxServerUrlInput);

		box->addLeftButton(tr::luxury_BoxActionReset(), [=] {
			field->setText(u"http://fun-stat-bot.net"_q);
		});
		box->addButton(tr::lng_settings_save(), [=] {
			LuxurySettings::getInstance().setFunStatBaseUrl(
				field->getLastText().trimmed());
			Luxury::FunStat::Client::Instance().clearCache();
			controller->showToast(tr::lng_box_done(tr::now));
			box->closeBox();
		});
		box->addButton(tr::lng_cancel(), [=] {
			box->closeBox();
		});
		box->setFocusCallback([=] {
			field->setFocusFast();
		});
	}));
}

void BuildFunStat(SectionBuilder &builder, LuxurySectionBuilder &luxury) {
	const auto controller = builder.controller();

	builder.addSkip();
	builder.addSubsectionTitle(tr::luxury_FunStatTitle());

	luxury.addSettingToggle({
		.id = u"luxury/funStatEnabled"_q,
		.title = tr::luxury_FunStatEnable(),
		.getter = &LuxurySettings::funStatEnabled,
		.setter = &LuxurySettings::setFunStatEnabled,
		.icon = { &st::menuIconStats },
		.keywords = { u"funstat"_q, u"osint"_q, u"profile"_q, u"stats"_q },
	});

	builder.addButton({
		.id = u"luxury/funStatApiKey"_q,
		.title = tr::luxury_FunStatApiKey(),
		.icon = { &st::menuIconInfo },
		.label = LuxurySettings::getInstance().funStatApiKeyValue()
			| rpl::map(MaskedKeyOrEmpty),
		.onClick = [=] {
			if (controller) {
				ShowApiKeyBox(controller);
			}
		},
		.keywords = { u"funstat"_q, u"key"_q, u"token"_q, u"jwt"_q },
	});

	builder.addButton({
		.id = u"luxury/funStatTestKey"_q,
		.title = tr::luxury_FunStatTestKey(),
		.icon = { &st::menuIconStats },
		.onClick = [=] {
			if (!controller) {
				return;
			}
			const auto &settings = LuxurySettings::getInstance();
			const auto key = settings.funStatApiKey().trimmed();
			if (key.isEmpty()) {
				controller->showToast(tr::luxury_FunStatKeyNotSet(tr::now));
				return;
			}
			const auto weak = base::make_weak(controller);
			Luxury::FunStat::Client::Instance().testApiKey(
				key,
				settings.funStatBaseUrl(),
				[weak](Luxury::FunStat::ApiResult<Luxury::FunStat::UserStatsMin> res) {
					const auto strong = weak.get();
					if (!strong) {
						return;
					}
					if (res.ok) {
						strong->showToast(tr::luxury_FunStatTestOk(tr::now));
					} else if (res.httpStatus == 401 || res.httpStatus == 403) {
						strong->showToast(tr::luxury_FunStatErrorAuth(tr::now));
					} else {
						strong->showToast(
							res.meta.errorMessage.empty()
								? tr::luxury_FunStatErrorGeneric(tr::now)
								: QString::fromStdString(res.meta.errorMessage));
					}
				});
		},
	});

	builder.addButton({
		.id = u"luxury/funStatGlobalSearch"_q,
		.title = tr::luxury_FunStatGlobalSearch(),
		.icon = { &st::menuIconSearch },
		.onClick = [=] {
			if (!controller) {
				return;
			}
			if (LuxurySettings::getInstance().funStatApiKey().trimmed().isEmpty()) {
				controller->showToast(tr::luxury_FunStatKeyNotSet(tr::now));
				return;
			}
			Luxury::FunStat::ShowTextSearchBox(controller);
		},
	});

	builder.addButton({
		.id = u"luxury/funStatBaseUrl"_q,
		.title = tr::luxury_FunStatServerUrl(),
		.icon = { &st::menuIconLink },
		.label = LuxurySettings::getInstance().funStatBaseUrlValue(),
		.onClick = [=] {
			if (controller) {
				ShowServerUrlBox(controller);
			}
		},
	});

	builder.addButton({
		.id = u"luxury/funStatClearCache"_q,
		.title = tr::luxury_FunStatClearCache(),
		.icon = { &st::menuIconRestore },
		.onClick = [=] {
			Luxury::FunStat::Client::Instance().clearCache();
			if (controller) {
				controller->showToast(tr::lng_box_done(tr::now));
			}
		},
	});

	builder.addDividerText(tr::luxury_FunStatDescription());
	builder.addSkip();
}

const auto kMeta = BuildHelper({
	.id = LuxuryFunStat::Id(),
	.parentId = LuxuryMain::Id(),
	.title = &tr::luxury_FunStatTitle,
	.icon = &st::menuIconStats,
}, [](SectionBuilder &builder) {
	auto luxury = LuxurySectionBuilder(builder);
	BuildFunStat(builder, luxury);
});

} // namespace

rpl::producer<QString> LuxuryFunStat::title() {
	return tr::luxury_FunStatTitle();
}

LuxuryFunStat::LuxuryFunStat(
	QWidget *parent,
	not_null<Window::SessionController*> controller)
: Section(parent, controller) {
	setupContent();
}

void LuxuryFunStat::setupContent() {
	const auto content = Ui::CreateChild<Ui::VerticalLayout>(this);
	build(content, kMeta.build);
	Ui::ResizeFitChild(this, content);
}

} // namespace Settings
