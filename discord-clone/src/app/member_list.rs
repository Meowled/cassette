//! The people of the server in front, in the column at the right: the holders
//! of each role that is displayed separately, everybody else who is there, and
//! those who are not.
//!
//! A row is built when somebody comes into the list and stays until they leave.
//! Their status, name and colour change in it, so the list keeps its place and
//! nobody's decoration starts over because of somebody else.

use std::cmp::Reverse;

use super::user_popups::UserPopupCtx;
use super::*;
use crate::avatar_chip::avatar_chip;
use crate::backend::CustomRole;
use crate::controls::on_press_key;
use crate::live_dm_view::is_user_menu_press;
use crate::presence_dot::PresenceDot;
use crate::skeleton::{Skeleton, SkeletonKind};
use crate::styles::{MemberHeading, MemberRow, MemberRowAway, MemberRowFill, MemberScroll, MemberYou, RowFace};
use crate::theme;
use runtime_core::accessibility::Role;
use runtime_core::component;

const NAME_PX: f32 = 15.0;
const FACE_PX: f32 = 32.0;

/// A part of the list. They stand in this order.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Section {
    /// A role that is displayed separately, the highest first.
    Role { place: Reverse<i64>, id: i64, name: String },
    Online,
    Offline,
}

impl Section {
    fn heading(&self, people: usize) -> String {
        match self {
            Section::Role { name, .. } => format!("{} — {people}", name.to_uppercase()),
            Section::Online => format!("ONLINE — {people}"),
            Section::Offline => format!("OFFLINE — {people}"),
        }
    }
}

/// Where somebody stands who holds `roles`, the highest first.
fn section_of(here: bool, roles: Vec<CustomRole>) -> Section {
    if !here {
        return Section::Offline;
    }
    match roles.into_iter().find(|role| role.hoist) {
        Some(role) => Section::Role { place: Reverse(role.position), id: role.id, name: role.name },
        None => Section::Online,
    }
}

/// Somebody in the list. Sorting puts them where they stand in it.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Person {
    section: Section,
    /// The name shown for them, in lower case.
    name: String,
    id: i64,
    handle: String,
}

#[derive(Clone, Debug, PartialEq)]
enum Line {
    Heading { section: Section, people: usize },
    Person { id: i64, handle: String },
}

impl Line {
    /// What tells a line from the others. A heading with another count is
    /// another line.
    fn key(&self) -> String {
        match self {
            Line::Heading { section, people } => format!("{section:?} {people}"),
            Line::Person { id, handle } => format!("{id} {handle}"),
        }
    }
}

/// The list from the top down.
fn lines(mut people: Vec<Person>) -> Vec<Line> {
    people.sort();
    let mut lines = Vec::new();
    for part in people.chunk_by(|a, b| a.section == b.section) {
        lines.push(Line::Heading { section: part[0].section.clone(), people: part.len() });
        lines.extend(part.iter().map(|person| Line::Person { id: person.id, handle: person.handle.clone() }));
    }
    lines
}

/// What every row reads.
#[derive(Clone)]
struct List {
    /// Moves when a name, a role or who holds it changes.
    names: Memo<u64>,
    presence_role: PresenceRole,
    popup: UserPopupCtx,
}

pub(super) fn build(s: &ShellState) -> Element {
    let ShellState { active_live_server, live_members, loaded, member_panel_width, sidebar_width, .. } = s.clone();
    let names = memo(|| {
        crate::mentions::revision();
        crate::mentions::names_version()
    });
    let list = List { names, presence_role: s.presence_role(), popup: UserPopupCtx::of(s) };
    let presence_role = list.presence_role.clone();
    let shown = memo(move || {
        if active_live_server.get().is_none() {
            return Vec::new();
        }
        names.get();
        crate::mentions::people_revision();
        let person = |member: crate::moderation::MemberInfo| Person {
            section: section_of(is_here(presence_role(member.user_id)), crate::mentions::roles_of(member.user_id)),
            name: crate::auth::shown_name(&member.username).to_lowercase(),
            id: member.user_id,
            handle: member.username,
        };
        lines(live_members.get().into_iter().map(person).collect())
    });
    ui! {
        view(style = move || StyleRules {
            width: Some(px(member_list_width(sidebar_width, member_panel_width))),
            flex_shrink: Some(grow(0.0)),
            background: Some(col(BG_SIDEBAR)),
            border_left_width: Some(border_width(1.0)),
            border_left_color: Some(col(BORDER)),
            flex_direction: Some(FlexDirection::Column),
            overflow: Some(Overflow::Hidden),
            ..Default::default()
        }) {
            // Another server's list starts at its top.
            { switch(
                move || (loaded.get(), active_live_server.get()),
                move |(loaded, _): &(bool, Option<i64>)| {
                    if !loaded {
                        return ui! { Skeleton(kind = SkeletonKind::Members) };
                    }
                    let list = list.clone();
                    ui! { MemberLines(lines = shown, list = list) }
                },
            ) }
        }
    }
}

/// Whether a status colour is one of somebody who is there.
fn is_here(role: &str) -> bool {
    role != theme::TEXT_FAINT
}

#[component]
fn MemberLines(#[prop(required)] lines: Memo<Vec<Line>>, #[prop(required)] list: List) -> Element {
    ui! {
        scroll_view(style = MemberScroll(), test_id = "member-list") {
            for line in lines, key = line.key() {
                MemberLine(line = line, list = list.clone())
            }
        }
    }
}

/// A heading, or somebody: their picture with their status, and their name in
/// the colour of their role. A press opens their card beside the list, a right
/// press their menu.
#[component]
fn MemberLine(#[prop(required)] line: Line, #[prop(required)] list: List) -> Element {
    let (id, handle) = match line {
        Line::Heading { section, people } => {
            return ui! { text(style = MemberHeading()) { section.heading(people) } };
        }
        Line::Person { id, handle } => (id, handle),
    };
    let List { names, presence_role, popup } = list;
    let me = id == crate::auth::CURRENT_USER_ID.load(std::sync::atomic::Ordering::SeqCst);
    let row: Ref<ViewHandle> = Ref::new();
    let hovered = signal(false);
    let role = memo(move || presence_role(id));
    let away = memo(move || if is_here(role.get()) { MemberRowAway::No } else { MemberRowAway::Yes });
    let fill = memo(move || {
        if popup.is_open_for(id) {
            MemberRowFill::Open
        } else if hovered.get() {
            MemberRowFill::Lit
        } else {
            MemberRowFill::Rest
        }
    });
    let behind = move || match fill.get() {
        MemberRowFill::Rest => theme::BG_SECONDARY,
        MemberRowFill::Lit => theme::BG_HOVER,
        MemberRowFill::Open => theme::BG_SELECTED,
    };
    let face = avatar_chip(&handle, theme::ACCENT, FACE_PX);
    let name = {
        let handle = handle.clone();
        move || {
            crate::mentions::people_revision();
            crate::auth::shown_name(&handle)
        }
    };
    let name_style = move || {
        names.get();
        let role_color = crate::mentions::name_color(&handle).filter(|hex| !hex.is_empty());
        StyleRules {
            flex_shrink: Some(grow(1.0)),
            min_width: Some(px(0.0)),
            max_lines: Some(1),
            font_size: Some(px(NAME_PX)),
            font_weight: Some(FontWeight::Medium),
            color: Some(match role_color {
                Some(hex) => theme::fixed(&hex),
                None if fill.get() == MemberRowFill::Rest => col(theme::TEXT_MUTED),
                None => col(theme::TEXT_NORMAL),
            }),
            ..Default::default()
        }
    };
    let press = move |ev: &TouchEvent| {
        if is_user_menu_press(ev) {
            popup.open(id, ev.window_position.x, ev.window_position.y, true);
        } else if ev.phase == TouchPhase::Ended {
            popup.open_beside(id, row);
        }
        TouchResponse::CONSUMED
    };
    ui! {
        view(style = MemberRow().away(away).fill(fill)) {
            view(style = RowFace()) {
                { face }
                { switch(
                    move || role.get(),
                    move |role| ui! { PresenceDot(test_id = dot_id(role), role = *role, ring = rx!(behind())) },
                ) }
            }
            text(style = name_style, test_id = "member-row-name") { name }
            if me {
                text(style = MemberYou()) { "(you)" }
            }
        }
        .bind(row)
        .a11y_role(Role::Button)
        .focusable(true)
        .on_key_down(on_press_key(move || popup.open_beside(id, row)))
        .on_hover(move |over| hovered.set(over))
        .on_touch(press)
    }
}

/// The test id that names the status of a colour.
fn dot_id(role: &str) -> &'static str {
    match role {
        theme::SUCCESS => "member-presence-online",
        theme::WARNING => "member-presence-away",
        theme::DANGER => "member-presence-dnd",
        _ => "member-presence-offline",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role(position: i64, name: &str, hoist: bool) -> CustomRole {
        CustomRole {
            id: position,
            server_id: 1,
            name: name.to_string(),
            color: String::new(),
            mentionable: false,
            hoist,
            position,
            permissions: Default::default(),
        }
    }

    fn person(section: Section, id: i64, name: &str) -> Person {
        Person { section, name: name.to_lowercase(), id, handle: name.to_string() }
    }

    /// The list as it reads.
    fn read(people: Vec<Person>) -> Vec<String> {
        lines(people)
            .into_iter()
            .map(|line| match line {
                Line::Heading { section, people } => section.heading(people),
                Line::Person { handle, .. } => handle,
            })
            .collect()
    }

    #[test]
    fn the_highest_separate_role_decides_where_somebody_stands() {
        let roles = || vec![role(3, "Colour", false), role(2, "Crew", true), role(1, "Guest", true)];
        assert_eq!(section_of(true, roles()).heading(1), "CREW — 1");
        assert_eq!(section_of(true, vec![role(3, "Colour", false)]), Section::Online);
        assert_eq!(section_of(false, roles()), Section::Offline);
    }

    #[test]
    fn roles_stand_over_the_others_and_names_in_alphabetical_order() {
        let crew = section_of(true, vec![role(2, "Crew", true)]);
        let guest = section_of(true, vec![role(1, "Guest", true)]);
        let list = read(vec![
            person(Section::Offline, 1, "ada"),
            person(guest, 2, "Bo"),
            person(Section::Online, 3, "Zoe"),
            person(Section::Online, 4, "cleo"),
            person(crew, 5, "Dan"),
        ]);
        assert_eq!(
            list,
            ["CREW — 1", "Dan", "GUEST — 1", "Bo", "ONLINE — 2", "cleo", "Zoe", "OFFLINE — 1", "ada"]
        );
    }

    #[test]
    fn two_roles_of_one_name_are_two_sections() {
        let one = section_of(true, vec![role(2, "Crew", true)]);
        let other = section_of(true, vec![role(1, "Crew", true)]);
        let list = lines(vec![person(one, 1, "ada"), person(other, 2, "bo")]);
        assert_eq!(list.len(), 4);
        assert_ne!(list[0].key(), list[2].key());
    }
}
