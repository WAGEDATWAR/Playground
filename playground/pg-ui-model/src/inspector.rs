//! The resident inspector's model (Stage 1, milestone 1.7; Blueprint section 14): what a focused resident is
//! doing and feeling, what they remember (with the reason each memory matters now), how they stand with
//! others and what they said lately. Pure data in, a widget tree out; the runtime fills [`ResidentView`]
//! from the world, the shell draws the tree.

use crate::types::Text;
use crate::widget::{Tree, Widget};
use pg_game::id::EntityId;

/// One line of a remembered conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// Text that was generated or recorded.
    Written(String),
    /// A fallback line: a string-table key with the speaker's and listener's first names to fill in.
    Key {
        key: String,
        name: String,
        other: String,
        /// The topic of a remembered conversation a looking-back line refers to (`memory.phrase.<topic>`).
        memory: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryRow {
    /// String key of the one-line summary (`{other}` is filled in), if the memory has one.
    pub summary_key: Option<String>,
    pub other: String,
    pub importance: i32,
    pub persistent: bool,
    /// Why it matters now ("important (60)", "recent", ...).
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationshipRow {
    pub other: String,
    /// The label id (`friend`, `wary`, ...); its string key is `relationship.<id>`.
    pub label: String,
    pub affinity: i32,
    pub last_topic: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversationRow {
    pub summary_key: Option<String>,
    pub other: String,
    pub tone: String,
    /// Whether the words were recorded (generated); otherwise they are the fallback lines.
    pub recorded: bool,
    /// `(speaker's name, what was said)`.
    pub lines: Vec<(String, Said)>,
}

/// One line of the day's plan and the reason it is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanRow {
    /// Minutes of the day.
    pub from: u32,
    pub to: u32,
    pub action: String,
    /// The pack whose action this is; `None` for the game's own.
    pub pack: Option<String>,
    /// The planner's own sentence for the decision (attributed to a pack when one was involved).
    pub because: String,
    /// Whether the resident is in this stretch now.
    pub now: bool,
}

/// Everything the inspector shows about one resident.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResidentView {
    pub id: EntityId,
    pub name: String,
    /// The string key of the occupation's name (`occupation.barista`; a pack's own is `<pack>.<...>`).
    pub occupation: Option<String>,
    pub mood: String,
    /// -500 (reserved) to 500 (outgoing).
    pub outgoing: i32,
    /// What they are doing (an action id, or `free`).
    pub activity: String,
    /// The pack whose action they are doing; `None` for the game's own.
    pub activity_pack: Option<String>,
    pub talking_with: Option<String>,
    /// `(need id, level 0..=1000)`; its string key is `need.<id>`.
    pub needs: Vec<(String, i32)>,
    pub memories: Vec<MemoryRow>,
    pub relationships: Vec<RelationshipRow>,
    pub conversations: Vec<ConversationRow>,
    /// What content packs are doing to this resident right now.
    pub pack_effects: Vec<PackEffectRow>,
    /// The data packs keep about this resident, and what changes it.
    pub pack_components: Vec<PackComponentRow>,
    /// How packs would move this resident's answer if someone they know proposed a plan now.
    pub pack_pair_effects: Vec<PairEffectRow>,
    /// Today's plans whose answer packs moved, as recorded when the answer was given.
    pub plan_answers: Vec<PlanAnswerRow>,
    /// Today's reservations in time order, with the reason for each.
    pub plan: Vec<PlanRow>,
    /// What was dropped from the day and why, and the latest thing that went wrong.
    pub plan_notes: Vec<String>,
}

/// One hook point's effect: the combined value and which pack gave which answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackEffectRow {
    pub point: String,
    pub value: i64,
    pub packs: Vec<(String, i64)>,
}

/// One pack component on this resident.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackComponentRow {
    pub component: String,
    pub fields: Vec<(String, i64)>,
    /// The pack's systems and event handlers that may change it; empty while the pack is quarantined.
    pub changed_by: Vec<String>,
}

/// A hook effect that depends on who the other person is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairEffectRow {
    pub other: String,
    pub effect: PackEffectRow,
}

/// A plan whose answer packs moved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanAnswerRow {
    pub proposer: String,
    pub invitee: String,
    /// The plan's state (`accepted`, `declined`, ...); its string key is `ui.inspect.plan_state.<id>`.
    pub state: String,
    /// The clamped shift of the invitee's regard, and each pack's own answer.
    pub shift: i64,
    pub packs: Vec<(String, i64)>,
}

/// `hardy 700, tai_chi 60`.
fn answers(packs: &[(String, i64)]) -> String {
    let by: Vec<String> = packs.iter().map(|(p, a)| format!("{p} {a}")).collect();
    by.join(", ")
}

/// An action's name, with the pack it comes from when a pack added it.
fn action_name(action: &str, pack: Option<&String>, t: Text) -> String {
    match pack {
        Some(p) => t("ui.inspect.pack_action", &[("action", action), ("pack", p)]),
        None => action.to_owned(),
    }
}

/// What content packs are doing to this resident, one line each: actions of theirs in today's plan, hook
/// answers, the data they keep, and plan answers. The inspector's developer section, and what
/// `pg residents inspect` prints.
pub fn pack_lines(v: &ResidentView, t: Text) -> Vec<String> {
    let mut rows = Vec::new();
    let mut planned: Vec<(&String, &String)> = v
        .plan
        .iter()
        .filter_map(|r| Some((&r.action, r.pack.as_ref()?)))
        .collect();
    planned.sort();
    planned.dedup();
    for (action, pack) in planned {
        rows.push(t(
            "ui.inspect.pack_planned",
            &[("action", action), ("pack", pack)],
        ));
    }
    for e in &v.pack_effects {
        rows.push(t(
            "ui.inspect.effect",
            &[
                ("point", &e.point),
                ("value", &e.value.to_string()),
                ("packs", &answers(&e.packs)),
            ],
        ));
    }
    for c in &v.pack_components {
        let args = [
            ("component", c.component.as_str()),
            ("fields", &answers(&c.fields)),
            ("by", &c.changed_by.join(", ")),
        ];
        rows.push(if c.changed_by.is_empty() {
            t("ui.inspect.pack_data_idle", &args[..2])
        } else {
            t("ui.inspect.pack_data", &args)
        });
    }
    for a in &v.plan_answers {
        rows.push(t(
            "ui.inspect.plan_answer",
            &[
                ("proposer", &a.proposer),
                ("invitee", &a.invitee),
                (
                    "state",
                    &t(&format!("ui.inspect.plan_state.{}", a.state), &[]),
                ),
                ("shift", &a.shift.to_string()),
                ("packs", &answers(&a.packs)),
            ],
        ));
    }
    for p in &v.pack_pair_effects {
        rows.push(t(
            "ui.inspect.pair_effect",
            &[
                ("other", &p.other),
                ("point", &p.effect.point),
                ("value", &p.effect.value.to_string()),
                ("packs", &answers(&p.effect.packs)),
            ],
        ));
    }
    rows
}

fn clock(minutes: u32) -> String {
    format!("{:02}:{:02}", (minutes / 60) % 24, minutes % 60)
}

fn plan_rows(v: &ResidentView, t: Text) -> Vec<Widget> {
    let mut rows: Vec<Widget> = Vec::new();
    for r in &v.plan {
        let line = t(
            if r.now {
                "ui.inspect.plan_now"
            } else {
                "ui.inspect.plan_row"
            },
            &[
                ("from", &clock(r.from)),
                ("to", &clock(r.to)),
                ("action", &action_name(&r.action, r.pack.as_ref(), t)),
                ("because", &r.because),
            ],
        );
        rows.push(Widget::Note(line));
    }
    if rows.is_empty() {
        rows.push(Widget::Note(t("ui.inspect.plan_empty", &[])));
    }
    for n in &v.plan_notes {
        rows.push(Widget::Note(t("ui.inspect.plan_note", &[("note", n)])));
    }
    rows
}

/// The inspector's window contents.
/// `dev` is developer mode: it adds what content packs are doing to this resident.
pub fn tree(v: &ResidentView, t: Text, dev: bool) -> Tree {
    let mut w = vec![Widget::Heading(v.name.clone())];
    let job = v
        .occupation
        .as_ref()
        .map_or_else(String::new, |o| t(o, &[]));
    w.push(Widget::Label(t(
        "ui.inspect.summary",
        &[
            ("job", &job),
            ("mood", &t(&format!("mood.{}", v.mood), &[])),
        ],
    )));
    let trait_key = match v.outgoing {
        o if o >= 150 => "ui.inspect.trait.outgoing",
        o if o <= -150 => "ui.inspect.trait.reserved",
        _ => "ui.inspect.trait.balanced",
    };
    w.push(Widget::Note(t(
        "ui.inspect.personality",
        &[("trait", &t(trait_key, &[]))],
    )));
    w.push(Widget::Note(match &v.talking_with {
        Some(other) => t("ui.inspect.talking", &[("other", other)]),
        None => t(
            "ui.inspect.doing",
            &[(
                "activity",
                &action_name(&v.activity, v.activity_pack.as_ref(), t),
            )],
        ),
    }));
    let mut sections: Vec<Widget> = Vec::new();
    sections.push(Widget::Group {
        border: crate::widget::Border::between(1, crate::widget::BorderTone::Normal),
        title: t("ui.inspect.needs", &[]),
        children: v
            .needs
            .iter()
            .map(|(id, level)| Widget::Progress {
                label: t(&format!("need.{id}"), &[]),
                permille: u32::try_from((*level).clamp(0, 1000)).unwrap_or(0),
            })
            .collect(),
    });
    sections.push(Widget::Group {
        border: crate::widget::Border::between(1, crate::widget::BorderTone::Normal),
        title: t("ui.inspect.plan", &[]),
        children: plan_rows(v, t),
    });
    sections.push(Widget::Group {
        border: crate::widget::Border::between(1, crate::widget::BorderTone::Normal),
        title: t("ui.inspect.memories", &[]),
        children: if v.memories.is_empty() {
            vec![Widget::Note(t("ui.inspect.none", &[]))]
        } else {
            v.memories
                .iter()
                .map(|m| {
                    let what = m
                        .summary_key
                        .as_ref()
                        .map_or_else(|| m.other.clone(), |k| t(k, &[("other", &m.other)]));
                    let why = if m.reasons.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", m.reasons.join(", "))
                    };
                    Widget::Note(format!("{what}{why}"))
                })
                .collect()
        },
    });
    sections.push(Widget::Group {
        border: crate::widget::Border::between(1, crate::widget::BorderTone::Normal),
        title: t("ui.inspect.relationships", &[]),
        children: if v.relationships.is_empty() {
            vec![Widget::Note(t("ui.inspect.none", &[]))]
        } else {
            v.relationships
                .iter()
                .map(|r| {
                    Widget::Note(t(
                        "ui.inspect.relationship",
                        &[
                            ("other", &r.other),
                            ("label", &t(&format!("relationship.{}", r.label), &[])),
                            ("affinity", &r.affinity.to_string()),
                        ],
                    ))
                })
                .collect()
        },
    });
    let mut talks = Vec::new();
    for c in &v.conversations {
        let head = c
            .summary_key
            .as_ref()
            .map_or_else(|| c.other.clone(), |k| t(k, &[("other", &c.other)]));
        talks.push(Widget::Label(format!(
            "{head} [{}]",
            t(
                if c.recorded {
                    "ui.inspect.recorded"
                } else {
                    "ui.inspect.rebuilt"
                },
                &[]
            )
        )));
        for (speaker, said) in &c.lines {
            let text = match said {
                Said::Written(s) => s.clone(),
                Said::Key {
                    key,
                    name,
                    other,
                    memory,
                } => {
                    let phrase = memory
                        .as_ref()
                        .map_or_else(String::new, |m| t(&format!("memory.phrase.{m}"), &[]));
                    t(
                        key,
                        &[("name", name), ("other", other), ("memory", &phrase)],
                    )
                }
            };
            talks.push(Widget::Note(format!("{speaker}: {text}")));
        }
    }
    if talks.is_empty() {
        talks.push(Widget::Note(t("ui.inspect.none", &[])));
    }
    let packs = if dev { pack_lines(v, t) } else { Vec::new() };
    if !packs.is_empty() {
        sections.push(Widget::Group {
            border: crate::widget::Border::between(1, crate::widget::BorderTone::Normal),
            title: t("ui.inspect.pack_effects", &[]),
            children: packs.into_iter().map(Widget::Note).collect(),
        });
    }
    sections.push(Widget::Group {
        border: crate::widget::Border::between(1, crate::widget::BorderTone::Normal),
        title: t("ui.inspect.conversations", &[]),
        children: talks,
    });
    // The sections scroll inside a bounded height, with a line between neighbours, so a long history never
    // makes the window taller than the screen.
    w.push(Widget::Scroll {
        max_height: 380,
        children: vec![Widget::Stack(sections)],
    });
    Tree::new(t("ui.inspect.title", &[]), w)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_game::id::Kind;

    fn show(key: &str, args: &[(&str, &str)]) -> String {
        if args.is_empty() {
            key.to_owned()
        } else {
            let a: Vec<String> = args.iter().map(|(k, v)| format!("{k}={v}")).collect();
            format!("{key}{{{}}}", a.join(","))
        }
    }

    fn view() -> ResidentView {
        ResidentView {
            id: EntityId::new(Kind::Pawn, 1),
            name: "Ivan Bauer".into(),
            occupation: Some("occupation.gardener".into()),
            mood: "content".into(),
            outgoing: 320,
            activity: "idle_at".into(),
            activity_pack: None,
            talking_with: None,
            needs: vec![("hunger".into(), 640), ("social".into(), 2000)],
            memories: vec![MemoryRow {
                summary_key: Some("memory.conversation.food".into()),
                other: "Tess".into(),
                importance: 40,
                persistent: false,
                reasons: vec!["recent".into(), "involves them".into()],
            }],
            relationships: vec![RelationshipRow {
                other: "Tess Fischer".into(),
                label: "friendly".into(),
                affinity: 320,
                last_topic: Some("food".into()),
            }],
            plan: vec![
                PlanRow {
                    from: 480,
                    to: 780,
                    action: "idle_at".into(),
                    pack: None,
                    because: "A required duty was placed.".into(),
                    now: false,
                },
                PlanRow {
                    from: 780,
                    to: 840,
                    action: "tai_chi.practise".into(),
                    pack: Some("tai_chi".into()),
                    because: "A commitment was moved from slot 26 to slot 27.".into(),
                    now: true,
                },
            ],
            plan_notes: vec!["A commitment at slot 30 could not be kept.".into()],
            pack_effects: vec![PackEffectRow {
                point: "need.decay_modifier".into(),
                value: 700,
                packs: vec![("hardy".into(), 700)],
            }],
            pack_components: vec![
                PackComponentRow {
                    component: "tai_chi.poise".into(),
                    fields: vec![("calm".into(), 300), ("sessions".into(), 2)],
                    changed_by: vec!["system tai_chi.settle".into(), "event task.done".into()],
                },
                PackComponentRow {
                    component: "broken.c".into(),
                    fields: vec![("v".into(), 1)],
                    changed_by: Vec::new(),
                },
            ],
            pack_pair_effects: vec![PairEffectRow {
                other: "Tess Fischer".into(),
                effect: PackEffectRow {
                    point: "commitment.accept_modifier".into(),
                    value: 60,
                    packs: vec![("tai_chi".into(), 60)],
                },
            }],
            plan_answers: vec![PlanAnswerRow {
                proposer: "Tess Fischer".into(),
                invitee: "Ivan Bauer".into(),
                state: "accepted".into(),
                shift: 90,
                packs: vec![("sour".into(), -20), ("tai_chi".into(), 110)],
            }],
            conversations: vec![ConversationRow {
                summary_key: Some("memory.conversation.food".into()),
                other: "Tess".into(),
                tone: "friendly".into(),
                recorded: false,
                lines: vec![
                    (
                        "Ivan".into(),
                        Said::Key {
                            key: "dialogue.food.1".into(),
                            name: "Ivan".into(),
                            other: "Tess".into(),
                            memory: None,
                        },
                    ),
                    ("Tess".into(), Said::Written("Same here.".into())),
                ],
            }],
        }
    }

    #[test]
    fn the_inspector_shows_state_memories_with_reasons_relationships_and_lines() {
        let snap = tree(&view(), &show, true).snapshot(None);
        for want in [
            "Ivan Bauer",
            "ui.inspect.summary{job=occupation.gardener,mood=mood.content}",
            "ui.inspect.doing{activity=idle_at}",
            "need.hunger",
            "memory.conversation.food{other=Tess} (recent, involves them)",
            "ui.inspect.relationship{other=Tess Fischer,label=relationship.friendly,affinity=320}",
            "dialogue.food.1{name=Ivan,other=Tess,memory=}",
            "ui.inspect.personality{trait=ui.inspect.trait.outgoing}",
            "Tess: Same here.",
            "ui.inspect.rebuilt",
            "ui.inspect.plan_row{from=08:00,to=13:00,action=idle_at,because=A required duty was placed.}",
            "ui.inspect.plan_now{from=13:00,to=14:00,action=ui.inspect.pack_action{action=tai_chi.practise,pack=tai_chi},because=A commitment was moved from slot 26 to slot 27.}",
            "ui.inspect.plan_note{note=A commitment at slot 30 could not be kept.}",
            "ui.inspect.effect{point=need.decay_modifier,value=700,packs=hardy 700}",
            "ui.inspect.pack_planned{action=tai_chi.practise,pack=tai_chi}",
            "ui.inspect.pack_data{component=tai_chi.poise,fields=calm 300, sessions 2,by=system tai_chi.settle, event task.done}",
            "ui.inspect.pack_data_idle{component=broken.c,fields=v 1}",
            "ui.inspect.plan_answer{proposer=Tess Fischer,invitee=Ivan Bauer,state=ui.inspect.plan_state.accepted,shift=90,packs=sour -20, tai_chi 110}",
            "ui.inspect.pair_effect{other=Tess Fischer,point=commitment.accept_modifier,value=60,packs=tai_chi 60}",
        ] {
            assert!(snap.contains(want), "missing {want:?} in\n{snap}");
        }
    }

    #[test]
    fn levels_are_clamped_and_empty_sections_say_so_and_talking_replaces_the_activity() {
        let mut v = view();
        v.memories.clear();
        v.relationships.clear();
        v.conversations.clear();
        v.plan.clear();
        v.plan_notes.clear();
        v.talking_with = Some("Tess".into());
        let snap = tree(&v, &show, true).snapshot(None);
        assert_eq!(snap.matches("ui.inspect.none").count(), 3, "{snap}");
        assert!(snap.contains("ui.inspect.plan_empty"), "{snap}");
        assert!(
            snap.contains("ui.inspect.talking{other=Tess}") && !snap.contains("ui.inspect.doing")
        );
        assert!(
            snap.contains("need.social: 100%"),
            "an out-of-range level is held at full: {snap}"
        );
    }

    #[test]
    fn pack_effects_show_only_in_developer_mode() {
        let plain = tree(&view(), &show, false).snapshot(None);
        assert!(
            !plain.contains("ui.inspect.pack_effects")
                && !plain.contains("need.decay_modifier")
                && !plain.contains("ui.inspect.pack_data")
                && !plain.contains("ui.inspect.plan_answer"),
            "{plain}"
        );
        let dev = tree(&view(), &show, true).snapshot(None);
        assert!(
            dev.contains("ui.inspect.pack_effects") && dev.contains("need.decay_modifier"),
            "{dev}"
        );
    }
}
