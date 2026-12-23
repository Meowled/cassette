//! Discord's click / right-click on a user: a profile card (avatar, name,
//! role, member-since date, mutual servers, Message / Add Friend) and a user
//! context menu (Profile, Mention, Message, friend and block actions,
//! moderation, Copy User ID). Both float at the press position over a
//! transparent full-window catcher that closes them.
//!
//! The open popup and the fetched profile live in `ShellState`
//! (`user_popup` / `user_profile`), owned by `app_shell`, so the async
//! profile fetch can always write its result.

use crate::card_head::CardHead;
use crate::menu::MenuItem;
use crate::moderation::{Act, Case};
use crate::presence_dot::{DotSize, PresenceDot};
use crate::styles::CardScroll;
use crate::text_button::{ButtonKind, TextButton};
use crate::theme;
use super::*;

use crate::backend::UserProfile;
use runtime_core::{on_scope_drop, ViewHandle};

/// Which popup is open, for whom, and where it was opened (window
/// coordinates of the press).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum UserPopup {
    Card { user_id: i64, x: f32, y: f32 },
    Menu { user_id: i64, x: f32, y: f32 },
}

impl UserPopup {
    /// Whose popup it is.
    pub(crate) fn user_id(self) -> i64 {
        match self {
            UserPopup::Card { user_id, .. } | UserPopup::Menu { user_id, .. } => user_id,
        }
    }
}

/// The handles a user press needs, all `Copy`.
#[derive(Clone, Copy)]
pub(crate) struct UserPopupCtx {
    popup: Signal<Option<UserPopup>>,
    profile: Signal<Option<UserProfile>>,
    /// The server in front: the popup shows the person's roles in it, and what
    /// a moderator can do to them there.
    server: Memo<Option<i64>>,
    /// The conversation in front, where "Mention" writes.
    conversation: Memo<Option<i64>>,
    blocked: Signal<Vec<crate::blocks::BlockedUser>>,
    live_rev: Signal<u32>,
}

impl UserPopupCtx {
    pub(super) fn of(s: &ShellState) -> Self {
        UserPopupCtx {
            popup: s.user_popup,
            profile: s.user_profile,
            server: s.server_in_front,
            conversation: s.on_screen,
            blocked: s.blocked_users,
            live_rev: s.live_revision,
        }
    }

    /// Open the card (or, with `menu`, the context menu) for `user_id` at
    /// window position (`x`, `y`), and fetch the profile it shows.
    pub(crate) fn open(self, user_id: i64, x: f32, y: f32, menu: bool) {
        self.popup.set(Some(if menu {
            UserPopup::Menu { user_id, x, y }
        } else {
            UserPopup::Card { user_id, x, y }
        }));
        self.refresh(user_id);
    }

    /// Open the card of `user_id` beside their row in a list: at its left, or
    /// where there is no room for a card, at its right.
    pub(super) fn open_beside(self, user_id: i64, row: Ref<ViewHandle>) {
        let row = row.with(|r| r.absolute_frame()).flatten().unwrap_or_default();
        let left = row.x - CARD_W - 2.0 * WINDOW_EDGE;
        let x = if left > 0.0 { left } else { row.x + row.width + 2.0 * WINDOW_EDGE };
        self.open(user_id, x - PRESS_X, row.y + PRESS_Y, false);
    }

    /// Whether the card or the menu of `user_id` is open. Reactive.
    pub(super) fn is_open_for(self, user_id: i64) -> bool {
        self.popup.get().is_some_and(|open| open.user_id() == user_id)
    }

    /// (Re)fetch `user_id`'s profile; a different user's stale profile is
    /// cleared first so the popup never shows the wrong person.
    pub(crate) fn refresh(self, user_id: i64) {
        if self.profile.get().map(|p| p.user_id) != Some(user_id) {
            self.profile.set(None);
        }
        let (popup, profile) = (self.popup, self.profile);
        let server_id = self.server.get();
        runtime_core::spawn_then_in(
            // Anchored on the app shell: the profile signal lives there, and
            // a popup that closes tears down the node that started this fetch.
            &crate::app::shell_alive(),
            crate::backend::get_user_profile(user_id, server_id),
            move |result| match result {
                Ok(p) => profile.set(Some(p)),
                // There is nothing to put on a card of them. Their menu does
                // without a profile.
                Err(why) => {
                    if matches!(popup.get(), Some(UserPopup::Card { user_id: open, .. }) if open == user_id) {
                        popup.set(None);
                        crate::toast::failed(why);
                    }
                }
            },
        );
    }

    /// A press handler for a user's avatar or name: a primary click opens the
    /// card, a right-click (a secondary press, which only ever delivers
    /// `Began`) opens the context menu.
    pub(crate) fn on_press(self, user_id: i64) -> impl Fn(&TouchEvent) -> TouchResponse + Clone {
        move |ev: &TouchEvent| {
            let p = ev.window_position;
            let secondary = runtime_shared::touch::pointer_button().opens_context_menu();
            match ev.phase {
                TouchPhase::Began if secondary => self.open(user_id, p.x, p.y, true),
                TouchPhase::Ended if !secondary => self.open(user_id, p.x, p.y, false),
                _ => {}
            }
            TouchResponse::CONSUMED
        }
    }
}

/// "Oct 26, 2026" for an epoch-milliseconds instant, in local time.
pub(super) fn short_date(ms: i64) -> String {
    let (day, _, _) = local_day_clock(ms.div_euclid(1000));
    let (y, mo, d) = civil_ymd_from_day(day);
    let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
        [(mo - 1) as usize];
    format!("{month} {d}, {y}")
}

/// The "Member since" line for the profile popover. A zero `created_at`
/// means the account-creation time is unknown, so the row shows only the
/// server-join date when one is known, and is omitted entirely otherwise.
fn member_since(created_at: i64, joined_server_at: Option<i64>) -> Option<String> {
    if created_at == 0 {
        return joined_server_at.map(|j| format!("joined this server {}", short_date(j)));
    }
    let created = short_date(created_at);
    Some(match joined_server_at {
        Some(j) => format!("{}  ·  joined this server {}", created, short_date(j)),
        None => created,
    })
}

/// The least room between a popup and the window's edge.
const WINDOW_EDGE: f32 = 8.0;
/// How far a popup opens to the right of a press, and how far above it.
const PRESS_X: f32 = 8.0;
const PRESS_Y: f32 = 16.0;

/// Keep a `w` x `h` box opened at (`x`, `y`) inside the window.
fn place(x: f32, y: f32, w: f32, h: f32) -> (f32, f32) {
    let vp = viewport_size().get();
    let left = (x + PRESS_X).min(vp.width - w - WINDOW_EDGE).max(WINDOW_EDGE);
    let top = (y - PRESS_Y).min(vp.height - h - WINDOW_EDGE).max(WINDOW_EDGE);
    (left, top)
}

pub(super) struct UserPopupsParts {
    pub(super) user_popup_el: Element,
}

pub(super) fn build(s: &ShellState) -> UserPopupsParts {
    let ShellState { on_dm_message: open_dm, profile_mode, user_popup, user_profile, .. } = s.clone();
    let ctx = UserPopupCtx::of(s);
    // Rebuilding a card starts its decoration and its effect over, so the key
    // holds what the popup shows and nothing that moves for other reasons (a
    // new message, someone coming online: the dot on the card reads that by
    // itself). `names_version` covers names, members and roles.
    let presence_role = s.presence_role();
    let user_popup_el = switch(
        move || {
            let popup = user_popup.get()?;
            let profile = user_profile.get().filter(|p| p.user_id == popup.user_id());
            crate::mentions::revision();
            Some((popup, profile, crate::mentions::names_version()))
        },
        move |open: &Option<(UserPopup, Option<UserProfile>, u64)>| {
            let Some((popup, profile, _names_version)) = open.clone() else {
                return ui! { view(style = StyleRules { width: Some(px(0.0)), height: Some(px(0.0)), ..Default::default() }) {} };
            };
            let body = match popup {
                UserPopup::Card { x, y, .. } => profile_card(profile, x, y, ctx, open_dm.clone(), profile_mode, presence_role.clone()),
                UserPopup::Menu { user_id, x, y } => user_menu(user_id, profile, x, y, ctx, open_dm.clone()),
            };
            ui! {
                view(style = StyleRules {
                    position: Some(Position::Absolute),
                    left: Some(px(0.0)),
                    top: Some(px(0.0)),
                    width: Some(pct(100.0)),
                    height: Some(pct(100.0)),
                    ..Default::default()
                }) {
                    { body }
                }
                // Any press outside the popup closes it (the popup itself
                // consumes its own presses).
                .on_touch(move |ev| {
                    if ev.phase == TouchPhase::Began {
                        user_popup.set(None);
                    }
                    TouchResponse::CONSUMED
                })
            }
        },
    );
    UserPopupsParts { user_popup_el }
}

const CARD_W: f32 = 300.0;
/// How tall a card is taken to be until it has been laid out.
const CARD_FIRST_H: f32 = 360.0;

fn profile_card(
    profile: Option<UserProfile>,
    x: f32,
    y: f32,
    ctx: UserPopupCtx,
    open_dm: Rc<dyn Fn(i64)>,
    profile_mode: Signal<bool>,
    presence_role: PresenceRole,
) -> Element {
    let effect = signal(profile.as_ref().and_then(|p| p.profile_effect.clone()));
    // Roles, a bio and shared servers each make a card taller, so where it
    // goes follows the height it really has.
    let height = signal(CARD_FIRST_H);
    let frame = move || {
        let (left, top) = place(x, y, CARD_W, height.get());
        StyleRules {
            position: Some(Position::Absolute),
            left: Some(px(left)),
            top: Some(px(top)),
            width: Some(px(CARD_W)),
            max_height: Some(px(viewport_size().get().height - 2.0 * WINDOW_EDGE)),
            background: Some(col(theme::BG_USER_PANEL)),
            overflow: Some(Overflow::Hidden),
            ..crate::style_helpers::popover_panel()
        }
    };
    let measure = move |card: &ViewHandle| {
        let sizes = card.on_layout(move |_, h| height.set(h));
        on_scope_drop(move || drop(sizes));
    };
    let Some(p) = profile else {
        return ui! {
            view(style = frame) {
                text(style = StyleRules { padding_top: Some(px(24.0)), padding_bottom: Some(px(24.0)), padding_left: Some(px(16.0)), color: Some(col(TEXT_MUTED)), ..Default::default() }) { "Loading…".to_string() }
            }
            .on_touch(|_| TouchResponse::CONSUMED)
        };
    };
    let label = StyleRules {
        font_size: Some(px(12.0)),
        font_weight: Some(FontWeight::Bold),
        color: Some(col(TEXT)),
        text_transform: Some(TextTransform::Uppercase),
        margin_top: Some(px(12.0)),
        margin_bottom: Some(px(4.0)),
        ..Default::default()
    };
    let value = StyleRules { font_size: Some(px(14.0)), color: Some(col(TEXT_CHANNEL)), ..Default::default() };
    let since = member_since(p.created_at, p.joined_server_at);
    let mutual = if p.mutual_servers.is_empty() {
        None
    } else {
        Some((
            format!("Mutual servers — {}", p.mutual_servers.len()),
            p.mutual_servers.iter().map(|s| s.1.clone()).collect::<Vec<_>>().join(", "),
        ))
    };
    let user_id = p.user_id;
    let name = p.username.clone();
    let shown = p.display_name.clone().unwrap_or_else(|| p.username.clone());
    let about_el = (!p.about.is_empty()).then(|| {
        let (about_label, about_value, about) = (label.clone(), value.clone(), p.about.clone());
        ui! {
            view(style = StyleRules { flex_direction: Some(FlexDirection::Column), ..Default::default() }) {
                text(style = about_label) { "About me".to_string() }
                text(style = about_value) { about }
            }
        }
    });
    // The action row: your own card edits your profile; anyone else's
    // offers Message plus the friend action that fits.
    let actions: Element = if p.relationship == "self" {
        ui! {
            TextButton(label = "Edit Profile", on_press = move || {
                ctx.popup.set(None);
                profile_mode.set(true);
            })
        }
    } else {
        let blocked = p.blocked;
        let friend: Option<(&str, ButtonKind)> = match p.relationship.as_str() {
            _ if blocked => Some(("Unblock", ButtonKind::Secondary)),
            "none" => Some(("Add Friend", ButtonKind::Success)),
            "incoming" => Some(("Accept Request", ButtonKind::Success)),
            "outgoing" => Some(("Request Sent", ButtonKind::Secondary)),
            _ => None,
        };
        let waits = !blocked && p.relationship == "outgoing";
        let relationship = p.relationship.clone();
        let friend_name = name.clone();
        ui! {
            view(style = StyleRules { flex_direction: Some(FlexDirection::Row), gap: Some(px(8.0)), ..Default::default() }) {
                TextButton(label = "Message", wide = true, on_press = move || {
                    ctx.popup.set(None);
                    (open_dm)(user_id);
                })
                if let Some((label_text, kind)) = friend {
                    TextButton(
                        label = label_text,
                        kind = kind,
                        wide = true,
                        disabled = waits,
                        on_press = {
                            let relationship = relationship.clone();
                            let friend_name = friend_name.clone();
                            move || {
                                if blocked {
                                    block_action(false, user_id, ctx, None);
                                } else {
                                    friend_action(&relationship, user_id, friend_name.clone(), ctx, None);
                                }
                            }
                        },
                    )
                }
            }
        }
    };
    ui! {
        view(style = frame) {
            scroll_view(style = CardScroll()) {
                CardHead(name = name.clone()) {
                    PresenceDot(size = DotSize::Card, role = rx!(presence_role(user_id)), ring = theme::BG_USER_PANEL)
                }
                view(style = StyleRules {
                    flex_direction: Some(FlexDirection::Column),
                    padding_top: Some(px(8.0)),
                    padding_bottom: Some(px(16.0)),
                    padding_left: Some(px(16.0)),
                    padding_right: Some(px(16.0)),
                    ..Default::default()
                }) {
                    text(style = StyleRules { font_size: Some(px(20.0)), font_weight: Some(FontWeight::Bold), color: Some(col(TEXT)), ..Default::default() }) { shown.clone() }
                    text(style = StyleRules { font_size: Some(px(14.0)), color: Some(col(TEXT_MUTED)), ..Default::default() }) { name.clone() }
                    if let Some(role) = &p.server_role {
                        text(style = StyleRules { font_size: Some(px(12.0)), color: Some(col(TEXT_MUTED)), margin_top: Some(px(2.0)), ..Default::default() }) { role.clone() }
                    }
                    { role_chips(user_id, p.server_role.is_some(), label.clone()) }
                    if let Some(el) = about_el {
                        el
                    }
                    if let Some(since) = &since {
                        text(style = label.clone()) { "Member since".to_string() }
                        text(style = value.clone()) { since.clone() }
                    }
                    if let Some((title, names)) = &mutual {
                        text(style = label.clone()) { title.clone() }
                        text(style = value.clone()) { names.clone() }
                    }
                    view(style = StyleRules { height: Some(px(16.0)), ..Default::default() }) {}
                    { actions }
                }
            }
            crate::profile_effects::EffectOverlay(effect, "profile-effect")
        }
        .on_mount(measure)
        .on_touch(|_| TouchResponse::CONSUMED)
    }
}

/// The member's named roles as chips. Admins can take one away (×) or give
/// any role they lack (the dimmed "+" chips).
fn role_chips(user_id: i64, in_server: bool, label: StyleRules) -> Element {
    use discord_server::server_roles::CustomRole;
    let held = crate::mentions::roles_of(user_id);
    let manage = in_server && crate::mentions::can(discord_server::permissions::Permissions::MANAGE_ROLES);
    let mine = crate::mentions::my_rank();
    let missing: Vec<CustomRole> = if manage {
        // Only roles below the user's own can be handed out.
        crate::mentions::roles()
            .roles
            .into_iter()
            .filter(|r| !held.iter().any(|h| h.id == r.id))
            .filter(|r| mine.outranks(discord_server::permissions::Rank::Role(r.position)))
            .collect()
    } else {
        Vec::new()
    };
    if !in_server || (held.is_empty() && missing.is_empty()) {
        return ui! { view {} };
    }
    let chip = |r: &CustomRole, add: bool| -> Element {
        let role_id = r.id;
        let fill = if r.color.is_empty() { col(theme::TEXT_MUTED) } else { theme::fixed(&r.color) };
        let text = if add { format!("+ {}", r.name) } else if manage { format!("{}  ×", r.name) } else { r.name.clone() };
        // The "+ role" chip the robot suite presses to hand the role out.
        let test_id: &'static str = if add { "card-role-give" } else { "card-role-hold" };
        ui! {
            view(style = StyleRules {
                flex_direction: Some(FlexDirection::Row),
                align_items: Some(AlignItems::Center),
                gap: Some(px(5.0)),
                height: Some(px(22.0)),
                padding_left: Some(px(6.0)),
                padding_right: Some(px(8.0)),
                background: Some(col(if add { theme::BG_USER_PANEL } else { theme::BG_TERTIARY })),
                ..rounded(4.0)
            }, test_id = test_id) {
                view(style = StyleRules {
                    width: Some(px(10.0)),
                    height: Some(px(10.0)),
                    background: Some(fill),
                    ..rounded(5.0)
                }) {}
                text(style = StyleRules {
                    font_size: Some(px(12.0)),
                    color: Some(col(if add { TEXT_MUTED } else { TEXT_CHANNEL })),
                    ..Default::default()
                }) { text }
            }
            .on_touch(move |ev| {
                if ev.phase == TouchPhase::Ended && manage {
                    runtime_core::spawn_then_in(
                        // Anchored on the app shell: the success path refetches
                        // roles into shared state via mentions::load_roles.
                        &crate::app::shell_alive(),
                        crate::backend::assign_role(role_id, user_id, add),
                        move |result| match result {
                            Ok(()) => {
                                if let Some(sid) = crate::mentions::server_id() {
                                    crate::mentions::load_roles(sid);
                                }
                            }
                            Err(why) => crate::toast::failed(why),
                        },
                    );
                }
                TouchResponse::CONSUMED
            })
        }
    };
    let chips: Vec<Element> = held.iter().map(|r| chip(r, false)).chain(missing.iter().map(|r| chip(r, true))).collect();
    ui! {
        view(style = StyleRules { flex_direction: Some(FlexDirection::Column), ..Default::default() }) {
            text(style = label) { "Roles".to_string() }
            view(style = StyleRules {
                flex_direction: Some(FlexDirection::Row),
                flex_wrap: Some(runtime_core::FlexWrap::Wrap),
                gap: Some(px(4.0)),
                ..Default::default()
            }) { chips }
        }
    }
}

/// The friend entry in the menu of somebody the user stands in `relationship`
/// to, and what is said once it is done.
fn friend_entry(relationship: &str, name: &str) -> (&'static str, String) {
    match relationship {
        "none" => ("Add Friend", format!("Friend request sent to {name}")),
        "incoming" => ("Accept Friend Request", format!("{name} is now your friend")),
        "outgoing" => ("Cancel Friend Request", "Friend request cancelled".to_string()),
        _ => ("Remove Friend", format!("{name} is no longer your friend")),
    }
}

/// Send, accept, cancel or end a friendship, whichever fits `relationship`,
/// then refresh the profile so the card shows the new one. `said` goes into a
/// toast once it is done, for a menu that is gone by then. A refusal always does.
fn friend_action(relationship: &str, user_id: i64, username: String, ctx: UserPopupCtx, said: Option<String>) {
    let relationship = relationship.to_string();
    runtime_core::spawn_then_in(
        // Anchored on the app shell: the follow-up refresh writes the shell's
        // profile signal, and this fires from the popup that closes over it.
        &crate::app::shell_alive(),
        async move {
            match relationship.as_str() {
                "none" => crate::backend::send_friend_request(username).await,
                "incoming" => crate::backend::accept_friend_request(user_id).await,
                "outgoing" => crate::backend::decline_or_cancel(user_id).await,
                _ => crate::backend::remove_friend(user_id).await,
            }
        },
        move |result| {
            match (result, said) {
                (Err(why), _) => crate::toast::failed(why),
                (Ok(_), Some(said)) => crate::toast::done(said),
                (Ok(_), None) => {}
            }
            ctx.refresh(user_id);
        },
    );
}

/// Block or unblock somebody. `said` is for a menu, as in [`friend_action`].
fn block_action(block: bool, user_id: i64, ctx: UserPopupCtx, said: Option<String>) {
    crate::blocks::set_blocked(user_id, block, ctx.blocked, ctx.live_rev, move || {
        if let Some(said) = said {
            crate::toast::done(said);
        }
        ctx.refresh(user_id);
    });
}

const MENU_W: f32 = 220.0;

fn user_menu(
    user_id: i64,
    profile: Option<UserProfile>,
    x: f32,
    y: f32,
    ctx: UserPopupCtx,
    open_dm: Rc<dyn Fn(i64)>,
) -> Element {
    // (label, red, action); `None` is a divider.
    let mut items: Vec<Option<(String, bool, Rc<dyn Fn()>)>> = Vec::new();
    let close = move || ctx.popup.set(None);
    items.push(Some(("Profile".to_string(), false, Rc::new(move || {
        ctx.popup.set(Some(UserPopup::Card { user_id, x, y }));
    }))));
    let name = profile.as_ref().map(|p| p.username.clone());
    let me = profile.as_ref().is_some_and(|p| p.relationship == "self");
    if let (Some(name), Some(conversation)) = (name, ctx.conversation.get()) {
        items.push(Some(("Mention".to_string(), false, Rc::new(move || {
            close();
            drafts::add(conversation, &format!("@{name} "));
        }))));
    }
    if let Some(p) = profile.as_ref().filter(|_| !me) {
        let dm = open_dm.clone();
        items.push(Some(("Message".to_string(), false, Rc::new(move || {
            close();
            (dm)(user_id);
        }))));
        items.push(None);
        let shown = crate::auth::shown_name(&p.username);
        let blocked = p.blocked;
        if !blocked {
            let (label, said) = friend_entry(&p.relationship, &shown);
            let (rel, uname) = (p.relationship.clone(), p.username.clone());
            items.push(Some((label.to_string(), p.relationship == "friends", Rc::new(move || {
                friend_action(&rel, user_id, uname.clone(), ctx, Some(said.clone()));
                close();
            }))));
        }
        let (block_label, block_said) =
            if blocked { ("Unblock", format!("{shown} is no longer blocked")) } else { ("Block", format!("{shown} is blocked")) };
        items.push(Some((block_label.to_string(), !blocked, Rc::new(move || {
            block_action(!blocked, user_id, ctx, Some(block_said.clone()));
            close();
        }))));
        // Moderation, for someone holding the permission and acting on a
        // member ranked below them (the backend enforces the same rules).
        use discord_server::permissions::Permissions as P;
        let is_member = crate::mentions::username_of(user_id).is_some();
        let server = ctx.server.get().filter(|_| is_member && crate::mentions::my_rank().outranks(crate::mentions::rank_of(user_id)));
        if let Some(server_id) = server {
            let allowed = [(Act::Kick, P::KICK_MEMBERS), (Act::TimeOut, P::MODERATE_MEMBERS), (Act::Ban, P::BAN_MEMBERS)]
                .into_iter()
                .filter(|&(_, needs)| crate::mentions::can(needs));
            let mut acts = allowed.map(|(act, _)| {
                let ask = move || {
                    close();
                    crate::moderation::ask(Case { act, server_id, user_id });
                };
                Some((format!("{} {shown}", act.name()), act != Act::TimeOut, Rc::new(ask) as Rc<dyn Fn()>))
            }).peekable();
            if acts.peek().is_some() {
                items.push(None);
            }
            items.extend(acts);
        }
    }
    items.push(None);
    items.push(Some(("Copy User ID".to_string(), false, Rc::new(move || {
        crate::toast::copy(user_id.to_string(), "User ID copied");
        close();
    }))));

    // About how tall it will be, to place it: a row or a line with the gap
    // after it, and the panel's own padding.
    let est_h = items.iter().map(|i| if i.is_some() { 34.0 } else { 11.0 }).sum::<f32>() + 14.0;
    let (left, top) = place(x, y, MENU_W, est_h);
    let rows: Vec<Element> = items.into_iter().map(|item| match item {
        None => ui! { view(style = crate::styles::MenuDivider()) {} },
        Some((label, red, action)) => ui! {
            MenuItem(test_id = "user-menu-action", label = label, danger = red, on_press = move || (action)())
        },
    }).collect();
    ui! {
        view(style = StyleRules {
            position: Some(Position::Absolute),
            left: Some(px(left)),
            top: Some(px(top)),
            width: Some(px(MENU_W)),
            ..crate::style_helpers::menu_panel()
        }) { rows }
        .on_touch(|_| TouchResponse::CONSUMED)
    }
}

#[cfg(test)]
mod user_popup_tests {
    use super::member_since;

    #[test]
    fn member_since_omits_epoch_created_at() {
        // No account-creation time and no join date: the whole row is omitted.
        assert_eq!(member_since(0, None), None);
        // Epoch created_at but a join date: joined-only, never the epoch date.
        let joined_only = member_since(0, Some(1_700_000_000_000)).expect("join date renders");
        assert!(joined_only.starts_with("joined this server "));
        assert!(!joined_only.contains('·'));
        // A real created_at keeps the current combined string.
        let combined = member_since(1_600_000_000_000, Some(1_700_000_000_000)).expect("dates render");
        assert!(combined.contains('·'));
        assert!(combined.contains("joined this server"));
        // A real created_at with no join date: just the created date.
        let created_only = member_since(1_600_000_000_000, None).expect("created date renders");
        assert!(!created_only.contains('·'));
        assert!(!created_only.contains("joined"));
    }
}
