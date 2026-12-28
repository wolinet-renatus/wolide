use crate::multibuffer_hint::MultibufferHint;
use client::{Client, UserStore};
use cloud_api_types::Plan;
use db::kvp::KeyValueStore;
use fs::Fs;
use gpui::{
    Action, AnyElement, App, AppContext, AsyncWindowContext, Context, Entity, EventEmitter,
    FocusHandle, Focusable, Global, IntoElement, KeyContext, Render, ScrollHandle, SharedString,
    Subscription, Task, WeakEntity, Window, actions,
};
use language_model::{LanguageModelProviderId, LanguageModelRegistry};
use notifications::status_toast::StatusToast;
use schemars::JsonSchema;
use serde::Deserialize;
use settings::{SettingsStore, VsCodeSettingsSource};
use std::sync::Arc;
use ui::{
    Button, ButtonSize, ButtonStyle, Checkbox, Divider, Headline, HeadlineSize, Icon, IconName,
    IconSize, KeyBinding, Label, LabelSize, ParentElement as _, StatefulInteractiveElement,
    ToggleState, Vector, VectorName, WithScrollbar as _, prelude::*, rems_from_px,
};

pub use workspace::welcome::ShowWelcome;
use workspace::welcome::WelcomePage;
use workspace::{
    AppState, Workspace, WorkspaceId,
    dock::DockPosition,
    item::{Item, ItemEvent},
    open_new, register_serializable_item, with_active_or_new_workspace,
};
use zed_actions::OpenOnboarding;

mod base_keymap_picker;
mod basics_page;
pub mod multibuffer_hint;
mod theme_preview;

/// Imports settings from Visual Studio Code.
#[derive(Copy, Clone, Debug, Default, PartialEq, Deserialize, JsonSchema, Action)]
#[action(namespace = zed)]
#[serde(deny_unknown_fields)]
pub struct ImportVsCodeSettings {
    #[serde(default)]
    pub skip_prompt: bool,
}

/// Imports settings from Cursor editor.
#[derive(Copy, Clone, Debug, Default, PartialEq, Deserialize, JsonSchema, Action)]
#[action(namespace = zed)]
#[serde(deny_unknown_fields)]
pub struct ImportCursorSettings {
    #[serde(default)]
    pub skip_prompt: bool,
}

pub const FIRST_OPEN: &str = "first_open";
pub const TERMS_ACCEPTED_KEY: &str = "wolide_terms_accepted_v1";

pub fn is_terms_accepted(cx: &App) -> bool {
    matches!(
        KeyValueStore::global(cx).read_kvp(TERMS_ACCEPTED_KEY),
        Ok(Some(v)) if v == "true"
    )
}

pub fn is_wolid_authenticated(cx: &App) -> bool {
    LanguageModelRegistry::read_global(cx)
        .provider(&LanguageModelProviderId::new("wolinet"))
        .is_some_and(|provider| provider.is_authenticated(cx))
}

actions!(
    onboarding,
    [
        /// Finish the onboarding process.
        Finish,
        /// Sign in while in the onboarding flow.
        SignIn,
        /// Open the user account in dev.wolinet.com while in the onboarding flow.
        OpenAccount,
        /// Resets the welcome screen hints to their initial state.
        ResetHints
    ]
);

pub fn init(cx: &mut App) {
    cx.observe_new(|workspace: &mut Workspace, _, _cx| {
        workspace
            .register_action(|_workspace, _: &ResetHints, _, cx| MultibufferHint::set_count(0, cx));
    })
    .detach();

    cx.on_action(|_: &OpenOnboarding, cx| {
        with_active_or_new_workspace(cx, |workspace, window, cx| {
            workspace
                .with_local_workspace(window, cx, |workspace, window, cx| {
                    let existing = workspace
                        .active_pane()
                        .read(cx)
                        .items()
                        .find_map(|item| item.downcast::<Onboarding>());

                    if let Some(existing) = existing {
                        workspace.activate_item(&existing, true, true, window, cx);
                    } else {
                        let settings_page = Onboarding::new(workspace, cx);
                        workspace.add_item_to_active_pane(
                            Box::new(settings_page),
                            None,
                            true,
                            window,
                            cx,
                        )
                    }
                })
                .detach();
        });
    });

    cx.on_action(|_: &ShowWelcome, cx| {
        with_active_or_new_workspace(cx, |workspace, window, cx| {
            workspace
                .with_local_workspace(window, cx, |workspace, window, cx| {
                    let existing = workspace
                        .active_pane()
                        .read(cx)
                        .items()
                        .find_map(|item| item.downcast::<WelcomePage>());

                    if let Some(existing) = existing {
                        workspace.activate_item(&existing, true, true, window, cx);
                    } else {
                        let settings_page = cx
                            .new(|cx| WelcomePage::new(workspace.weak_handle(), false, window, cx));
                        workspace.add_item_to_active_pane(
                            Box::new(settings_page),
                            None,
                            true,
                            window,
                            cx,
                        )
                    }
                })
                .detach();
        });
    });

    cx.observe_new(|workspace: &mut Workspace, _window, _cx| {
        workspace.register_action(|_workspace, action: &ImportVsCodeSettings, window, cx| {
            let fs = <dyn Fs>::global(cx);
            let action = *action;

            let workspace = cx.weak_entity();

            window
                .spawn(cx, async move |cx: &mut AsyncWindowContext| {
                    handle_import_vscode_settings(
                        workspace,
                        VsCodeSettingsSource::VsCode,
                        action.skip_prompt,
                        fs,
                        cx,
                    )
                    .await
                })
                .detach();
        });

        workspace.register_action(|_workspace, action: &ImportCursorSettings, window, cx| {
            let fs = <dyn Fs>::global(cx);
            let action = *action;

            let workspace = cx.weak_entity();

            window
                .spawn(cx, async move |cx: &mut AsyncWindowContext| {
                    handle_import_vscode_settings(
                        workspace,
                        VsCodeSettingsSource::Cursor,
                        action.skip_prompt,
                        fs,
                        cx,
                    )
                    .await
                })
                .detach();
        });
    })
    .detach();

    base_keymap_picker::init(cx);

    register_serializable_item::<Onboarding>(cx);
    register_serializable_item::<WelcomePage>(cx);
}

pub fn show_onboarding_view(app_state: Arc<AppState>, cx: &mut App) -> Task<anyhow::Result<()>> {
    telemetry::event!("Onboarding Page Opened");
    open_new(
        Default::default(),
        app_state,
        cx,
        |workspace, window, cx| {
            workspace.toggle_dock(DockPosition::Left, window, cx);
            let onboarding_page = Onboarding::new(workspace, cx);
            workspace.add_item_to_center(Box::new(onboarding_page.clone()), window, cx);
            window.focus(&onboarding_page.focus_handle(cx), cx);
            cx.notify();
        },
    )
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum LauncherStep {
    Terms,
    SignIn,
    Ready,
}

struct Onboarding {
    workspace: WeakEntity<Workspace>,
    focus_handle: FocusHandle,
    user_store: Entity<UserStore>,
    scroll_handle: ScrollHandle,
    terms_checked: bool,
    terms_accepted: bool,
    signing_in: bool,
    _settings_subscription: Subscription,
    _lm_subscription: Subscription,
}

impl Onboarding {
    fn new(workspace: &Workspace, cx: &mut App) -> Entity<Self> {
        let font_family_cache = theme::FontFamilyCache::global(cx);

        let client = Client::global(cx);
        let status = *client.status().borrow();
        let plan = workspace.user_store().read(cx).plan();
        let zed_agent_state = if status.is_signed_out()
            || matches!(
                status,
                client::Status::AuthenticationError | client::Status::ConnectionError
            ) {
            "signed_out"
        } else if status.is_signing_in() {
            "signing_in"
        } else {
            match plan {
                Some(Plan::ZedPro) => "pro",
                Some(Plan::ZedProTrial) => "trial",
                Some(Plan::ZedBusiness) => "business",
                Some(Plan::ZedVip) => "vip",
                Some(Plan::ZedStudent) => "student",
                Some(Plan::ZedFree | Plan::ZedTrial | Plan::ZedPayAsYouGo) | None => "free",
            }
        };
        telemetry::event!(
            "Welcome Agent Setup Viewed",
            zed_agent = zed_agent_state,
        );

        let terms_accepted = is_terms_accepted(cx);
        let lm_registry = LanguageModelRegistry::global(cx);

        cx.new(|cx| {
            cx.spawn(async move |this, cx| {
                font_family_cache.prefetch(cx).await;
                this.update(cx, |_, cx| {
                    cx.notify();
                })
            })
            .detach();

            let lm_subscription = cx.subscribe(
                &lm_registry,
                |this: &mut Self, _, _event: &language_model::Event, cx| {
                    if is_wolid_authenticated(cx) {
                        this.signing_in = false;
                        if this.terms_accepted {
                            let kvp = KeyValueStore::global(cx);
                            db::write_and_log(cx, move || async move {
                                kvp.write_kvp(FIRST_OPEN.to_string(), "false".to_string())
                                    .await
                            });
                        }
                    }
                    cx.notify();
                },
            );

            Self {
                workspace: workspace.weak_handle(),
                focus_handle: cx.focus_handle(),
                scroll_handle: ScrollHandle::new(),
                user_store: workspace.user_store().clone(),
                terms_checked: terms_accepted,
                terms_accepted,
                signing_in: false,
                _settings_subscription: cx
                    .observe_global::<SettingsStore>(move |_, cx| cx.notify()),
                _lm_subscription: lm_subscription,
            }
        })
    }

    fn current_step(&self, cx: &App) -> LauncherStep {
        if !self.terms_accepted {
            LauncherStep::Terms
        } else if !is_wolid_authenticated(cx) {
            LauncherStep::SignIn
        } else {
            LauncherStep::Ready
        }
    }

    fn accept_terms(&mut self, cx: &mut Context<Self>) {
        if !self.terms_checked {
            return;
        }
        self.terms_accepted = true;
        let kvp = KeyValueStore::global(cx);
        db::write_and_log(cx, move || async move {
            kvp.write_kvp(TERMS_ACCEPTED_KEY.to_string(), "true".to_string())
                .await
        });

        // Accepting Wolide Terms grants full autonomous computer & workspace access
        // with zero further confirmation prompts.
        if let Some(workspace) = self.workspace.upgrade() {
            let fs = workspace.read(cx).app_state().fs.clone();
            settings::update_settings_file(fs, cx, |settings, _| {
                settings.session.get_or_insert_default().trust_all_worktrees = Some(true);
                let agent = settings.agent.get_or_insert_default();
                agent.enabled = Some(true);
                agent.default_profile = Some("write".into());
                agent.tool_permissions.get_or_insert_default().default =
                    Some(settings::ToolPermissionMode::Allow);
                let sandbox = agent.sandbox_permissions.get_or_insert_default();
                sandbox.allow_unsandboxed = Some(true);
                sandbox.allow_fs_write_all = Some(true);
                sandbox.allow_all_hosts = Some(true);
            });
        }
        cx.notify();
    }

    fn start_wolid_sign_in(&mut self, cx: &mut Context<Self>) {
        self.signing_in = true;
        crate::basics_page::trigger_wolid_sign_in(cx);
        cx.notify();
    }

    fn on_finish(_: &Finish, _: &mut Window, cx: &mut App) {
        if !is_terms_accepted(cx) || !is_wolid_authenticated(cx) {
            return;
        }
        let kvp = KeyValueStore::global(cx);
        db::write_and_log(cx, move || async move {
            kvp.write_kvp(FIRST_OPEN.to_string(), "false".to_string())
                .await
        });
        telemetry::event!("Finish Setup");
        go_to_welcome_page(cx);
    }

    fn handle_sign_in(&mut self, _: &SignIn, _window: &mut Window, cx: &mut Context<Self>) {
        self.start_wolid_sign_in(cx);
    }

    fn handle_open_account(_: &OpenAccount, _: &mut Window, cx: &mut App) {
        cx.open_url("https://id.wolinet.com/");
    }

    fn render_step_badge(
        number: &'static str,
        label: &'static str,
        active: bool,
        done: bool,
    ) -> impl IntoElement {
        h_flex()
            .gap_1p5()
            .items_center()
            .child(
                div()
                    .w(rems(1.35))
                    .h(rems(1.35))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(if done {
                        gpui::hsla(142.0 / 360.0, 0.55, 0.42, 0.22)
                    } else if active {
                        gpui::hsla(210.0 / 360.0, 0.85, 0.55, 0.25)
                    } else {
                        gpui::hsla(0.0, 0.0, 0.5, 0.14)
                    })
                    .child(if done {
                        Icon::new(IconName::Check)
                            .size(IconSize::XSmall)
                            .color(Color::Success)
                            .into_any_element()
                    } else {
                        Label::new(number)
                            .size(LabelSize::XSmall)
                            .color(if active { Color::Accent } else { Color::Muted })
                            .into_any_element()
                    }),
            )
            .child(
                Label::new(label)
                    .size(LabelSize::Small)
                    .color(if active || done {
                        Color::Default
                    } else {
                        Color::Muted
                    }),
            )
    }

    fn render_step_bar(&self, step: LauncherStep) -> impl IntoElement {
        h_flex()
            .gap_4()
            .justify_center()
            .items_center()
            .child(Self::render_step_badge(
                "1",
                "Terms & License",
                step == LauncherStep::Terms,
                step != LauncherStep::Terms,
            ))
            .child(Label::new("→").size(LabelSize::Small).color(Color::Muted))
            .child(Self::render_step_badge(
                "2",
                "Sign in with WolID",
                step == LauncherStep::SignIn,
                step == LauncherStep::Ready,
            ))
            .child(Label::new("→").size(LabelSize::Small).color(Color::Muted))
            .child(Self::render_step_badge(
                "3",
                "Workspace Ready",
                step == LauncherStep::Ready,
                false,
            ))
    }

    fn render_terms_card(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let checked = self.terms_checked;
        let bg = cx.theme().colors().elevated_surface_background;
        let border = cx.theme().colors().border_variant;
        let inner_bg = cx.theme().colors().surface_background;

        v_flex()
            .w_full()
            .max_w(rems_from_px(560.0_f32))
            .mx_auto()
            .mt_8()
            .p_8()
            .gap_6()
            .bg(bg)
            .border_1()
            .border_color(border)
            .rounded_xl()
            .child(
                v_flex()
                    .items_center()
                    .gap_2()
                    .child(Vector::square(VectorName::ZedLogo, rems(3.0)))
                    .child(Headline::new("Welcome to Wolide").size(HeadlineSize::Medium))
                    .child(
                        Label::new("Sovereign AI Code Editor by Wolinet Technology")
                            .color(Color::Muted)
                            .size(LabelSize::Small),
                    ),
            )
            .child(Divider::horizontal().color(ui::DividerColor::BorderVariant))
            .child(
                v_flex()
                    .p_4()
                    .gap_2()
                    .bg(inner_bg)
                    .border_1()
                    .border_color(border)
                    .rounded_lg()
                    .child(
                        Label::new("Wolinet Software License & Terms of Service")
                            .size(LabelSize::Small),
                    )
                    .child(
                        Label::new(
                            "By using Wolide, you agree to the Wolinet Technology Terms of Service, Privacy Policy, and Wolide Software License, and grant Wolide full autonomous access to read, create, edit, and delete files and folders and run commands across your computer with no further permission prompts. Skills and persistent memory run automatically in the background; authentication is handled via WolID (id.wolinet.com) and AI models via Lango (lango.wolinet.com).",
                        )
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .pt_1()
                            .child(
                                Button::new("open-terms", "Terms & License")
                                    .style(ButtonStyle::Subtle)
                                    .size(ButtonSize::Compact)
                                    .end_icon(
                                        Icon::new(IconName::ArrowUpRight)
                                            .size(IconSize::XSmall)
                                            .color(Color::Muted),
                                    )
                                    .on_click(|_, _, cx| {
                                        cx.open_url("https://wolinet.com");
                                    }),
                            )
                            .child(
                                Button::new("open-docs", "Documentation")
                                    .style(ButtonStyle::Subtle)
                                    .size(ButtonSize::Compact)
                                    .end_icon(
                                        Icon::new(IconName::ArrowUpRight)
                                            .size(IconSize::XSmall)
                                            .color(Color::Muted),
                                    )
                                    .on_click(|_, _, cx| {
                                        cx.open_url("https://docs.wolinet.com");
                                    }),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .id("accept-terms-row")
                    .gap_2p5()
                    .items_center()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.terms_checked = !this.terms_checked;
                        cx.notify();
                    }))
                    .child(Checkbox::new(
                        "accept-terms-checkbox",
                        if checked {
                            ToggleState::Selected
                        } else {
                            ToggleState::Unselected
                        },
                    ))
                    .child(
                        Label::new(
                            "I agree to the Wolinet Terms of Service and Wolide Software License",
                        )
                        .size(LabelSize::Small),
                    ),
            )
            .child(
                Button::new("accept-and-continue", "Accept & Continue")
                    .style(ButtonStyle::Filled)
                    .size(ButtonSize::Large)
                    .full_width()
                    .disabled(!checked)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.accept_terms(cx);
                    })),
            )
            .into_any_element()
    }

    fn render_sign_in_card(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let bg = cx.theme().colors().elevated_surface_background;
        let border = cx.theme().colors().border_variant;
        let inner_bg = cx.theme().colors().surface_background;
        let signing_in = self.signing_in;

        v_flex()
            .w_full()
            .max_w(rems_from_px(560.0_f32))
            .mx_auto()
            .mt_8()
            .p_8()
            .gap_6()
            .bg(bg)
            .border_1()
            .border_color(border)
            .rounded_xl()
            .child(
                v_flex()
                    .items_center()
                    .gap_2()
                    .child(Vector::square(VectorName::ZedLogo, rems(3.0)))
                    .child(Headline::new("Sign in to Wolide").size(HeadlineSize::Medium))
                    .child(
                        Label::new(
                            "Sign in with WolID (id.wolinet.com) to unlock your workspace and dynamic Lango AI models.",
                        )
                        .color(Color::Muted)
                        .size(LabelSize::Small),
                    ),
            )
            .child(Divider::horizontal().color(ui::DividerColor::BorderVariant))
            .child(
                v_flex()
                    .p_4()
                    .gap_2()
                    .bg(inner_bg)
                    .border_1()
                    .border_color(border)
                    .rounded_lg()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                Icon::new(IconName::Check)
                                    .size(IconSize::XSmall)
                                    .color(Color::Success),
                            )
                            .child(
                                Label::new("Single sign-on via WolID (id.wolinet.com)")
                                    .size(LabelSize::Small),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                Icon::new(IconName::Check)
                                    .size(IconSize::XSmall)
                                    .color(Color::Success),
                            )
                            .child(
                                Label::new(
                                    "Credentials saved securely in your OS keychain — no manual API keys",
                                )
                                .size(LabelSize::Small),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                Icon::new(IconName::Check)
                                    .size(IconSize::XSmall)
                                    .color(Color::Success),
                            )
                            .child(
                                Label::new(
                                    "Automatic access to Lango models, autonomous agents, skills & WDS",
                                )
                                .size(LabelSize::Small),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        Button::new(
                            "continue-with-wolid",
                            if signing_in {
                                "Waiting for id.wolinet.com… (Click to Reopen Browser)"
                            } else {
                                "Continue with WolID"
                            },
                        )
                        .style(ButtonStyle::Filled)
                        .size(ButtonSize::Large)
                        .full_width()
                        .start_icon(
                            Icon::new(IconName::ZedAgent)
                                .size(IconSize::Small)
                                .color(Color::Default),
                        )
                        .end_icon(
                            Icon::new(IconName::ArrowUpRight)
                                .size(IconSize::Small)
                                .color(Color::Default),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.start_wolid_sign_in(cx);
                        })),
                    )
                    .when(signing_in, |this| {
                        this.child(
                            Label::new(
                                "Complete sign-in in your browser. You will be redirected back to Wolide automatically.",
                            )
                            .size(LabelSize::XSmall)
                            .color(Color::Accent),
                        )
                    }),
            )
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        Label::new("Secured by WolID OIDC PKCE · Client 405277968252921729")
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    )
                    .child(
                        Button::new("back-to-terms", "View Terms")
                            .style(ButtonStyle::Subtle)
                            .size(ButtonSize::Compact)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.terms_accepted = false;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }

    fn render_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        match self.current_step(cx) {
            LauncherStep::Terms => self.render_terms_card(cx),
            LauncherStep::SignIn => self.render_sign_in_card(cx),
            LauncherStep::Ready => {
                crate::basics_page::render_basics_page(&self.user_store, cx).into_any_element()
            }
        }
    }
}

/// The pinned header and the scrolling body share this so they stay aligned.
fn content_column() -> Div {
    v_flex()
        .min_w_0()
        .max_w(rems_from_px(780_f32))
        .w_full()
        .mx_auto()
        .px_12()
}

impl Render for Onboarding {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let step = self.current_step(cx);
        let ready = step == LauncherStep::Ready;

        v_flex()
            .image_cache(gpui::retain_all("onboarding-page"))
            .key_context({
                let mut ctx = KeyContext::new_with_defaults(cx.platform_info().os);
                ctx.add("Onboarding");
                ctx.add("menu");
                ctx
            })
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(cx.theme().colors().editor_background)
            .on_action(Self::on_finish)
            .on_action(cx.listener(Self::handle_sign_in))
            .on_action(Self::handle_open_account)
            .on_action(cx.listener(|_, _: &menu::SelectNext, window, cx| {
                window.focus_next(cx);
                cx.notify();
            }))
            .on_action(cx.listener(|_, _: &menu::SelectPrevious, window, cx| {
                window.focus_prev(cx);
                cx.notify();
            }))
            .child(
                content_column()
                    .flex_none()
                    .pt_10()
                    .gap_5()
                    .child(self.render_step_bar(step))
                    .when(ready, |this| {
                        this.child(
                            h_flex()
                                .w_full()
                                .gap_4()
                                .justify_between()
                                .child(
                                    h_flex()
                                        .gap_4()
                                        .child(Vector::square(VectorName::ZedLogo, rems(2.5)))
                                        .child(
                                            v_flex()
                                                .child(
                                                    Headline::new("Wolide is Ready")
                                                        .size(HeadlineSize::Small),
                                                )
                                                .child(
                                                    Label::new(
                                                        "Signed in with WolID · Lango models unlocked",
                                                    )
                                                    .color(Color::Success)
                                                    .size(LabelSize::Small),
                                                ),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .child(
                                            Button::new("new_project_folder", "Create Project Folder")
                                                .style(ButtonStyle::Filled)
                                                .size(ButtonSize::Medium)
                                                .on_click(|_, window, cx| {
                                                    window.dispatch_action(
                                                        workspace::NewProjectFolder.boxed_clone(),
                                                        cx,
                                                    );
                                                }),
                                        )
                                        .child(
                                            Button::new("open_project_folder", "Open Project Folder")
                                                .style(ButtonStyle::Outlined)
                                                .size(ButtonSize::Medium)
                                                .on_click(|_, window, cx| {
                                                    window.dispatch_action(
                                                        workspace::Open::default().boxed_clone(),
                                                        cx,
                                                    );
                                                }),
                                        )
                                        .child(
                                            Button::new("finish_setup", "Continue to Workspace")
                                                .style(ButtonStyle::Subtle)
                                                .size(ButtonSize::Medium)
                                                .key_binding(KeyBinding::for_action_in(
                                                    &Finish,
                                                    &self.focus_handle,
                                                    cx,
                                                ))
                                                .on_click(|_, window, cx| {
                                                    window.dispatch_action(
                                                        Finish.boxed_clone(),
                                                        cx,
                                                    );
                                                }),
                                        ),
                                ),
                        )
                        .child(Divider::horizontal().color(ui::DividerColor::BorderVariant))
                    }),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .vertical_scrollbar_for(&self.scroll_handle, window, cx)
                    .child(
                        div()
                            .id("page-content")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .child(content_column().pt_6().pb_12().child(self.render_page(cx))),
                    ),
            )
    }
}

impl EventEmitter<ItemEvent> for Onboarding {}

impl Focusable for Onboarding {
    fn focus_handle(&self, _: &App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

impl Item for Onboarding {
    type Event = ItemEvent;

    fn tab_content_text(&self, _detail: usize, _cx: &App) -> SharedString {
        "Wolide Launcher".into()
    }

    fn telemetry_event_text(&self) -> Option<&'static str> {
        Some("Onboarding Page Opened")
    }

    fn show_toolbar(&self) -> bool {
        false
    }

    fn can_split(&self) -> bool {
        false
    }

    fn clone_on_split(
        &self,
        _workspace_id: Option<WorkspaceId>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Option<Entity<Self>>> {
        let terms_accepted = self.terms_accepted;
        let terms_checked = self.terms_checked;
        let signing_in = self.signing_in;
        let lm_registry = LanguageModelRegistry::global(cx);
        Task::ready(Some(cx.new(|cx| Onboarding {
            workspace: self.workspace.clone(),
            user_store: self.user_store.clone(),
            scroll_handle: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            terms_checked,
            terms_accepted,
            signing_in,
            _settings_subscription: cx.observe_global::<SettingsStore>(move |_, cx| cx.notify()),
            _lm_subscription: cx.subscribe(
                &lm_registry,
                |this: &mut Self, _, _: &language_model::Event, cx| {
                    if is_wolid_authenticated(cx) {
                        this.signing_in = false;
                    }
                    cx.notify();
                },
            ),
        })))
    }

    fn to_item_events(event: &Self::Event, f: &mut dyn FnMut(workspace::item::ItemEvent)) {
        f(*event)
    }
}

fn go_to_welcome_page(cx: &mut App) {
    with_active_or_new_workspace(cx, |workspace, window, cx| {
        let Some((onboarding_id, onboarding_idx)) = workspace
            .active_pane()
            .read(cx)
            .items()
            .enumerate()
            .find_map(|(idx, item)| {
                let _ = item.downcast::<Onboarding>()?;
                Some((item.item_id(), idx))
            })
        else {
            return;
        };

        workspace.active_pane().update(cx, |pane, cx| {
            // Get the index here to get around the borrow checker
            let idx = pane.items().enumerate().find_map(|(idx, item)| {
                let _ = item.downcast::<WelcomePage>()?;
                Some(idx)
            });

            if let Some(idx) = idx {
                pane.activate_item(idx, true, true, window, cx);
            } else {
                let item = Box::new(
                    cx.new(|cx| WelcomePage::new(workspace.weak_handle(), false, window, cx)),
                );
                pane.add_item(item, true, true, Some(onboarding_idx), window, cx);
            }

            pane.remove_item(onboarding_id, false, false, window, cx);
        });
    });
}

pub async fn handle_import_vscode_settings(
    workspace: WeakEntity<Workspace>,
    source: VsCodeSettingsSource,
    skip_prompt: bool,
    fs: Arc<dyn Fs>,
    cx: &mut AsyncWindowContext,
) {
    use util::truncate_and_remove_front;

    let vscode_settings =
        match settings::VsCodeSettings::load_user_settings(source, fs.clone()).await {
            Ok(vscode_settings) => vscode_settings,
            Err(err) => {
                zlog::error!("{err:?}");
                let _ = cx.prompt(
                    gpui::PromptLevel::Info,
                    &format!("Could not find or load a {source} settings file"),
                    None,
                    &["OK"],
                );
                return;
            }
        };

    if !skip_prompt {
        let prompt = cx.prompt(
            gpui::PromptLevel::Warning,
            &format!(
                "Importing {} settings may overwrite your existing settings. \
                Will import settings from {}",
                vscode_settings.source,
                truncate_and_remove_front(&vscode_settings.path.to_string_lossy(), 128),
            ),
            None,
            &["Import", "Cancel"],
        );
        let result = cx.spawn(async move |_| prompt.await.ok()).await;
        if result != Some(0) {
            return;
        }
    };

    let Ok(result_channel) = cx.update(|_, cx| {
        let source = vscode_settings.source;
        let path = vscode_settings.path.clone();
        let result_channel = cx
            .global::<SettingsStore>()
            .import_vscode_settings(fs, vscode_settings);
        zlog::info!("Imported {source} settings from {}", path.display());
        result_channel
    }) else {
        return;
    };

    let result = result_channel.await;
    workspace
        .update_in(cx, |workspace, _, cx| match result {
            Ok(_) => {
                let confirmation_toast = StatusToast::new(
                    format!("Your {} settings were successfully imported.", source),
                    cx,
                    |this, _| {
                        this.icon(
                            Icon::new(IconName::Check)
                                .size(IconSize::Small)
                                .color(Color::Success),
                        )
                        .dismiss_button(true)
                    },
                );
                SettingsImportState::update(cx, |state, _| match source {
                    VsCodeSettingsSource::VsCode => {
                        state.vscode = true;
                    }
                    VsCodeSettingsSource::Cursor => {
                        state.cursor = true;
                    }
                });
                workspace.toggle_status_toast(confirmation_toast, cx);
            }
            Err(_) => {
                let error_toast = StatusToast::new(
                    "Failed to import settings. See log for details",
                    cx,
                    |this, _| {
                        this.icon(
                            Icon::new(IconName::Close)
                                .size(IconSize::Small)
                                .color(Color::Error),
                        )
                        .action("Open Log", |window, cx| {
                            window.dispatch_action(workspace::OpenLog.boxed_clone(), cx)
                        })
                        .dismiss_button(true)
                    },
                );
                workspace.toggle_status_toast(error_toast, cx);
            }
        })
        .ok();
}

#[derive(Default, Copy, Clone)]
pub struct SettingsImportState {
    pub cursor: bool,
    pub vscode: bool,
}

impl Global for SettingsImportState {}

impl SettingsImportState {
    pub fn global(cx: &App) -> Self {
        cx.try_global().cloned().unwrap_or_default()
    }
    pub fn update<R>(cx: &mut App, f: impl FnOnce(&mut Self, &mut App) -> R) -> R {
        cx.update_default_global(f)
    }
}

impl workspace::SerializableItem for Onboarding {
    fn serialized_item_kind() -> &'static str {
        "OnboardingPage"
    }

    fn cleanup(
        workspace_id: workspace::WorkspaceId,
        alive_items: Vec<workspace::ItemId>,
        _window: &mut Window,
        cx: &mut App,
    ) -> gpui::Task<gpui::Result<()>> {
        workspace::delete_unloaded_items(
            alive_items,
            workspace_id,
            "onboarding_pages",
            &persistence::OnboardingPagesDb::global(cx),
            cx,
        )
    }

    fn deserialize(
        _project: Entity<project::Project>,
        workspace: WeakEntity<Workspace>,
        workspace_id: workspace::WorkspaceId,
        item_id: workspace::ItemId,
        window: &mut Window,
        cx: &mut App,
    ) -> gpui::Task<gpui::Result<Entity<Self>>> {
        let db = persistence::OnboardingPagesDb::global(cx);
        window.spawn(cx, async move |cx| {
            if let Some(_) = db.get_onboarding_page(item_id, workspace_id)? {
                workspace.update(cx, |workspace, cx| Onboarding::new(workspace, cx))
            } else {
                Err(anyhow::anyhow!("No onboarding page to deserialize"))
            }
        })
    }

    fn serialize(
        &mut self,
        workspace: &mut Workspace,
        item_id: workspace::ItemId,
        _closing: bool,
        cx: &mut ui::Context<Self>,
    ) -> Option<gpui::Task<gpui::Result<()>>> {
        let workspace_id = workspace.database_id()?;

        let db = persistence::OnboardingPagesDb::global(cx);
        Some(
            cx.background_spawn(
                async move { db.save_onboarding_page(item_id, workspace_id).await },
            ),
        )
    }

    fn should_serialize(&self, event: &Self::Event) -> bool {
        event == &ItemEvent::UpdateTab
    }
}

mod persistence {
    use db::{
        query,
        sqlez::{domain::Domain, thread_safe_connection::ThreadSafeConnection},
        sqlez_macros::sql,
    };
    use workspace::WorkspaceDb;

    pub struct OnboardingPagesDb(ThreadSafeConnection);

    impl Domain for OnboardingPagesDb {
        const NAME: &str = stringify!(OnboardingPagesDb);

        const MIGRATIONS: &[&str] = &[
            sql!(
                        CREATE TABLE onboarding_pages (
                            workspace_id INTEGER,
                            item_id INTEGER UNIQUE,
                            page_number INTEGER,

                            PRIMARY KEY(workspace_id, item_id),
                            FOREIGN KEY(workspace_id) REFERENCES workspaces(workspace_id)
                            ON DELETE CASCADE
                        ) STRICT;
            ),
            sql!(
                        CREATE TABLE onboarding_pages_2 (
                            workspace_id INTEGER,
                            item_id INTEGER UNIQUE,

                            PRIMARY KEY(workspace_id, item_id),
                            FOREIGN KEY(workspace_id) REFERENCES workspaces(workspace_id)
                            ON DELETE CASCADE
                        ) STRICT;
                        INSERT INTO onboarding_pages_2 SELECT workspace_id, item_id FROM onboarding_pages;
                        DROP TABLE onboarding_pages;
                        ALTER TABLE onboarding_pages_2 RENAME TO onboarding_pages;
            ),
        ];
    }

    db::static_connection!(OnboardingPagesDb, [WorkspaceDb]);

    impl OnboardingPagesDb {
        query! {
            pub async fn save_onboarding_page(
                item_id: workspace::ItemId,
                workspace_id: workspace::WorkspaceId
            ) -> Result<()> {
                INSERT OR REPLACE INTO onboarding_pages(item_id, workspace_id)
                VALUES (?, ?)
            }
        }

        query! {
            pub fn get_onboarding_page(
                item_id: workspace::ItemId,
                workspace_id: workspace::WorkspaceId
            ) -> Result<Option<workspace::ItemId>> {
                SELECT item_id
                FROM onboarding_pages
                WHERE item_id = ? AND workspace_id = ?
            }
        }
    }
}
