# Binary Bugfix Specification

Binary Bugfix corrects defects in the Baldur's Gate 3 engine that cannot be resolved through game
data. This document describes each defect, the behaviour that replaces it, and the file that contains the
implementation. Entries are listed under the version that introduced them.

## Version 0.1.0

### 1. Reactions preserve critical hit rules

**Defect:** When a reaction modifies an attack roll, the critical result is determined again from the
die alone. Immunity to critical hits and effects that guarantee a critical hit are disregarded. A
natural 20 can therefore score a critical hit against an immune target, and an attack against a
paralysed target can lose its guaranteed critical hit.

**Replacement behaviour:** The critical hit rules that applied to the original roll also apply to the
modified roll. Immunity takes precedence over a guaranteed critical hit.

**Implementation:** [dll/src/crit_rules.rs](dll/src/crit_rules.rs)

### 2. Reactions preserve automatic hits and misses

**Defect:** When a reaction modifies an attack roll, the outcome is determined solely by comparing the
total with the target's Armour Class. A natural 20 can miss, and a natural 1 can hit.

**Replacement behaviour:** A modified attack roll follows the same rules as an unmodified one. A
critical success always hits, including one within an expanded critical range, and a critical failure
always misses. This applies to every reaction that modifies an attack roll, including those that
replace the die, such as Portent. Saving throws are unaffected.

**Implementation:** [dll/src/crit_rules.rs](dll/src/crit_rules.rs)

### 3. Reactions to saving throws respect an effect's other requirements

**Defect:** Some functors require both a saving throw result and other conditions. When a reaction
changes the result of the saving throw, the outcome of the entire requirement is reversed instead of just the saving throw. This allows functors that should fail on other requirements to pass. For example, a Piercing Shot saving throw that fails due to an interrupt can apply Gaping Wound for 4 turns instead of 2 even when the attacker does not have Crossbow Expert.

**Replacement behaviour:** The complete requirement is evaluated again using the changed saving throw
result. The effect applies only if the requirement as a whole is met.

**Implementation:** [dll/src/effect_conditions.rs](dll/src/effect_conditions.rs)

### 4. Line of sight affects attack rolls

**Defect:** The game does not penalise attacks against targets that cannot be seen due to line of sight obstructions. Clouds usually grant obscuration which grants advantage and disadvantage on attacks, but obscuration is a brightness model where the obscuration caused by a cloud can be negated by darkvision, letting darkvision creatures attack into clouds without penalty, and does not affect shots fired through it.

**Replacement behaviour:** An attacker without line of sight to the target has disadvantage. An
attacker has advantage against a target that has no line of sight to the attacker. If both conditions
apply, both modifiers are present and are resolved under the standard rules. Where obscurity and line
of sight give rise to the same modifier, it is applied once. The corresponding interface text is
included in all languages supported by the game, and mods may override it.

**Implementation:** [dll/src/attack_sight.rs](dll/src/attack_sight.rs),
[dll/src/added_texts.rs](dll/src/added_texts.rs)

### 5. Thrown weapons apply the Finesse property

**Defect:** Attack rolls for thrown weapons use the character's throwing ability, which is normally
Strength, and disregard the Finesse property.

**Replacement behaviour:** Where a throw would use Strength, a thrown weapon with the Finesse property
uses the higher of Strength and Dexterity for its attack roll. Creatures whose throws use a non-standard ability, such as Dexterity, are unaffected.

**Implementation:** [dll/src/finesse_throws.rs](dll/src/finesse_throws.rs)

### 6. Reaction attacks exclude the off-hand attack

**Defect:** When the dual-wielding toggle is enabled, attacks made as reactions, such as opportunity
attacks, also strike with the off-hand weapon without incurring an additional cost.

**Replacement behaviour:** Attacks initiated by the `UseAttack()` and `UseSpell()` functors never
include an off-hand strike, regardless of the toggle. Standard attacks continue to follow the toggle
and incur its cost.

**Implementation:** [dll/src/reaction_off_hand.rs](dll/src/reaction_off_hand.rs)

### 7. Items and scrolls use the highest class spellcasting ability

**Defect:** Spells cast from items and scrolls arbitrarily use the spellcasting ability of the last class acquired
that has one.

**Replacement behaviour:** The spellcasting ability with the highest modifier among the character's
classes is used. A subclass with a spellcasting ability replaces the spellcasting ability of the parent class. Where a class has no spellcasting ability it is treated as Intelligence.

**Implementation:** [dll/src/spell_ability.rs](dll/src/spell_ability.rs)

### 8. The combat log reports the ability used for spell save DCs

**Defect:** The combat log attributes a spell save DC to the caster's spellcasting ability, even when
the spell uses a different ability. The DC itself is correct, but the components shown may not equal
the total.

**Replacement behaviour:** The combat log reports the ability and modifier that were used to calculate
the DC. Battle Master manoeuvres are not covered.

**Implementation:** [dll/src/save_dc_log.rs](dll/src/save_dc_log.rs)

### 9. Sight through clouds is limited to the specified type

**Defect:** A character able to see through one type of cloud can also target through Fog Cloud. For
example, Devil's Sight, which grants sight through magical darkness, also permits targeting through
fog.

**Replacement behaviour:** `IgnoreSurfaceCover(X)` permits sight only through the specified type of
cloud.

**Implementation:** [dll/src/cloud_sight.rs](dll/src/cloud_sight.rs)

### 10. Ignored surfaces remain ignored alongside other surfaces

**Defect:** `IgnoreSurfaceCover(X)` prevents the specified surface from affecting a character, but only
while no other surface is present at the character's position. For example, a character that ignores
magical darkness can still be blinded by it while standing in fire.

**Replacement behaviour:** The specified surface has no effect on the character, regardless of any
other surface at the same position. The other surface affects the character as normal.

**Implementation:** [dll/src/ignored_surfaces.rs](dll/src/ignored_surfaces.rs)

### 11. Hidden party members join nearby combat

**Defect:** Sneaking and invisible party members remain outside a nearby combat until they are
revealed. They can move freely while the other participants act in turns.

**Replacement behaviour:** Sneaking and invisible party members join combat under the same distance and
sight rules as other party members. They remain hidden, joining does not direct enemies to their
position, and this behaviour does not initiate combat. Hidden enemies are unaffected.

**Implementation:** [dll/src/hidden_join.rs](dll/src/hidden_join.rs)

### 12. Resources remain displayed after a modded resource is removed

**Defect:** If a character retains an action resource from a mod that has been removed, other
resources, such as spell slots and Ki Points, may no longer be displayed when that character is
selected. The concealed resources remain usable.

**Replacement behaviour:** The interface disregards the undefined resource and displays all other
resources as normal. The undefined resource is not removed from the character.

**Implementation:** [dll/src/undefined_resources.rs](dll/src/undefined_resources.rs)

### 13. Disguised and Starry Form characters are shown in dialog

**Defect:** A character with a status in the `SG_Polymorph` group, such as a disguise or Starry Form, is
not shown in dialog unless that character is leading it.

**Replacement behaviour:** These characters are shown in dialog. Characters remain absent if their
form cannot take part in dialog, as indicated by the `SG_DropForNonMutingDialog` group, or if they
are in a Wild Shape form.

**Implementation:** [dll/src/polymorph_in_dialogs.rs](dll/src/polymorph_in_dialogs.rs)

### 14. "Hide Failed Perception Rolls" hides failed rolls with advantage or disadvantage

**Defect:** With this setting enabled, the combat log shows failed passive Perception, Survival and
Investigation rolls during exploration if they were made with advantage or disadvantage, or
with a substituted ability.

**Replacement behaviour:** With this setting enabled, the combat log omits all failed passive
Perception, Insight, Survival and Investigation rolls during exploration.

**Implementation:** [dll/src/failed_roll_log.rs](dll/src/failed_roll_log.rs)

### 15. "Hide Failed Perception Rolls" hides failed Perception and Insight rolls in dialog

**Defect:** With this setting enabled, failed passive Perception, Survival and Investigation rolls during
dialog are omitted from the dialog log, but are still revealed by a popup, its sound, and the combat
log.

**Replacement behaviour:** With this setting enabled, failed passive Perception and Insight rolls
during dialog are fully hidden.
Failed Survival and Investigation rolls are shown, subject to the "Hide Passive Rolls in Dialogues"
setting.

**Implementation:** [dll/src/failed_dialog_rolls.rs](dll/src/failed_dialog_rolls.rs) and
[dll/src/failed_roll_log.rs](dll/src/failed_roll_log.rs)

**Changes:**

- **v0.1.1:** Failed Survival and Investigation rolls are shown instead of hidden.

### 16. Undiscovered objects remain hidden during loading

**Defect:** When a save is loaded during play, undiscovered objects in the current area, such as dirt
mounds, become visible briefly before the loading screen appears.

**Replacement behaviour:** Undiscovered objects remain hidden while the current area is unloaded.
Objects discovered during play are revealed as normal.

**Implementation:** [dll/src/hidden_on_unload.rs](dll/src/hidden_on_unload.rs)

## Version 0.1.1

### 17. Invalid mod localization files are reported

**Issue:** The game crashes without explanation while loading a mod's XML localization file if the
`<contentList>` element contains a comment or text outside a `<content>` element.

**Replacement behaviour:** A message identifies the mod, the `.pak` file if it is packed, the file and the
line responsible. The game still closes when the message is dismissed. The crash is deliberately not prevented, so that mod
authors do not unknowingly release files that crash the game for players without Binary Bugfix.

**Implementation:** [dll/src/bad_localization.rs](dll/src/bad_localization.rs)

### 18. Script files with syntax errors are reported

**Issue:** The game crashes without explanation while loading if a `.khn` file in a
`Scripts/thoth/helpers` folder contains a syntax error. This applies to the folders of active mods and
to `Data/Scripts/thoth/helpers`, which is loaded regardless of which mods are active.

**Replacement behaviour:** A message identifies the mod and the `.pak` file, where applicable, and the
file, line and error responsible. The game still closes when the message is dismissed, for the same
reason as in entry 17. Errors that occur while a script is running do not crash the game and are not
reported.

**Implementation:** [dll/src/bad_script.rs](dll/src/bad_script.rs)

### 19. Dialog roll bonuses are always displayed

**Defect:** The bonuses that apply to a dialog roll are sometimes missing from the roll screen, with a
gap in their place. They still apply to the roll. This occurs when the game stutters as the screen
opens.

**Replacement behaviour:** The bonuses are displayed. After such a stutter, they may appear slightly late
and without their usual animation.

**Implementation:** [dll/src/card_sequence.rs](dll/src/card_sequence.rs)

### 20. Take All closes the window when no visible items remain

**Defect:** Some characters retain equipment that cannot be looted when they die, and the loot window does
not show it. Take All attempts to take this equipment as well, and the window remains open because that
fails.

**Replacement behaviour:** Take All disregards items that the window does not show. The window remains open
only if an item that it shows could not be taken.

**Implementation:** [dll/src/take_all.rs](dll/src/take_all.rs)

## Version 0.1.2

### 21. Any number of mods can extend the same stats entry

**Defect:** Mods extend a stats entry by defining it again with `using` and the entry's own name. The game
crashes while loading if an entry has seven or more such definitions, including the original. The mods
responsible are not at fault: each further definition is read inside the previous one, until the game's
stack is exhausted.

**Replacement behaviour:** The stats load correctly. When an entry has reached this limit, a message
identifies the entry and the mods that define it, because other players who use the same mods also need a
fix for this defect. The message is displayed once per session, unless the entries or mods change. All
affected entries are listed in `BinaryBugfix.log`.

**Compatibility:** [BG3 Stats Fix](https://github.com/Alyciazsa/BG3-Stats-Fix) corrects the same defect. If
it has already been applied, Binary Bugfix leaves it in place and does not display the message.

**Implementation:** [dll/src/long_inheritance.rs](dll/src/long_inheritance.rs). The approach is that of BG3
Stats Fix by Alyciazsa.

### 22. Tooltips at level up show when a spell or class action recharges

**Defect:** During character creation and when levelling up, the tooltips of spells and class actions do
not state when they recharge, for example after a short or long rest. The recharge is only displayed if
the class specifies its own for that spell.

**Replacement behaviour:** The tooltip displays the recharge of the spell itself, unless the class
specifies another.

**Implementation:** [dll/src/recharge_in_spell_picker.rs](dll/src/recharge_in_spell_picker.rs)

### 23. UI mods can show which spells are rituals at level up

**Issue:** During character creation and when levelling up, nothing shows that a spell is a ritual. UI mods
cannot add this, because the game does not provide the information to these screens.

**Replacement behaviour:** Spells to choose and spells granted by a class have an additional property,
`IsRitual`, which UI mods can use. Without such a mod, the screens are unchanged.

**Implementation:** [dll/src/ritual_in_spell_picker.rs](dll/src/ritual_in_spell_picker.rs)

### 24. No subclass is selected in advance when levelling up

**Defect:** When a character reaches the level that grants a subclass, one is already selected. The level
up screen therefore includes the features of that subclass from the start, which makes it unclear what
the class itself grants. The panel that announces the available subclasses is not displayed, and the
level up can be completed without choosing a subclass.

**Replacement behaviour:** No subclass is selected until the player chooses one, and the level up cannot
be completed before then. This also applies to Origin characters. If only one subclass is available, it
remains selected. Character creation, respeccing to level 1, and automatic level ups are unaffected.

**Setting:** To restore the original behaviour, set `NoDefaultSubclass = off` in `BinaryBugfix.ini`, in the
same folder as the DLL, and restart the game. The file is created when the game starts.

**Implementation:** [dll/src/level_up_without_subclass.rs](dll/src/level_up_without_subclass.rs)

### 25. The level up screen displays what each subclass grants

**Defect:** Classes added by mods can offer subclasses at more than one level. When the player selects the
second subclass, the level up screen no longer displays the features gained from the first, and displays
its spell choices as if the second subclass granted them. The character does gain the features.

**Replacement behaviour:** At a level that offers a subclass, the features and spell choices gained from
earlier subclasses are displayed with those of the class. The Subclass tab only displays what the selected
subclass grants. At other levels, the features gained from all of the character's subclasses are displayed.

**Implementation:** [dll/src/earlier_subclass.rs](dll/src/earlier_subclass.rs)

### 26. The spellbook displays the spells of every subclass with their class

**Defect:** Classes added by mods can offer subclasses at more than one level. The class tab in the
spellbook only displays spells granted by the class and by one of the character's subclasses. Spells
granted by any other subclass are displayed in the Common tab.

**Replacement behaviour:** The class tab displays the spells granted by every subclass of that class.

**Implementation:** [dll/src/spellbook_subclass.rs](dll/src/spellbook_subclass.rs)

### 27. New surfaces affect characters who are already standing in another surface

**Defect:** When a ground surface is created under a character who is already standing in a different one,
it does not affect them until they move. For example, Grease has no effect when cast on a character
standing in water or blood.

**Replacement behaviour:** The new surface affects the character immediately, as it does on bare ground.
Walking from one surface into another is unchanged.

**Implementation:** [dll/src/surface_on_surface.rs](dll/src/surface_on_surface.rs)

### 28. Damage dealt back to an attacker does not inherit the status of the original attack

**Defect:** When a passive feature or status responds to an attack by damaging the attacker, as with Armour
of Agathys, the damage inherits the status of the original attack. It counts as an attack, so bonuses that
require one, such as Hex, are added to it. If the original attack was a critical hit, the damage dice are
doubled.

**Replacement behaviour:** Damage dealt back to an attacker does not count as an attack or as a critical
hit. The conditions of the feature or status can still examine the original attack. Additional damage that
an attacker deals with their own hit is unchanged.

**Implementation:** [dll/src/damage_dealt_back.rs](dll/src/damage_dealt_back.rs)

### 29. The game does not subscribe to installed mods on mod.io

**Defect:** When the player is signed in to mod.io, the game subscribes to every installed mod that is
available there, without asking. It also downloads subscribed mods that are not installed. If the player
installs a mod manually and later deletes it, the game downloads it again.

**Replacement behaviour:** The game does not subscribe to mods by itself. Subscribed mods are still
downloaded. Existing subscriptions are not removed. The Subscribe button in the mod browser is replaced
with a Download button, which installs a mod without subscribing to it.

**Settings:** In `BinaryBugfix.ini`, `NoAutoSubscriptions = off` restores the automatic subscriptions, and
`DownloadWithoutSubscribing = off` restores the Subscribe button.

**Implementation:** [dll/src/automatic_subscriptions.rs](dll/src/automatic_subscriptions.rs),
[dll/src/download_without_subscribing.rs](dll/src/download_without_subscribing.rs)

### 30. Karmic Dice do not work against the player in dialog rolls

**Defect:** After a series of failed dialog rolls, Karmic Dice are intended to help the player by forcing a
success. In some dialogs they force another failure instead, even if the character has Reliable Talent.
This occurs when a skill or ability check is set up as a check by the character against themself, which
Karmic Dice treat as a roll that is intended to fail.

**Replacement behaviour:** Karmic Dice help the player to succeed in every dialog roll, as they already do
in most dialogs. Rolls outside dialogs are unchanged.

**Implementation:** [dll/src/karmic_dialog_rolls.rs](dll/src/karmic_dialog_rolls.rs)
