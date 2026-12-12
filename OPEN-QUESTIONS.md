# Open Questions

Standing Q&A file: Claude collects questions here so Ben can answer them in one
go; answered questions are folded into the matching manifest in docs/manifests/ (marked *(Qn)*)
and removed.

(Q1–Q32 and Q35 answered; Q31 = M7 on hold until Ben decides hosting. Standing
instruction: report any contradictions between RB5 values and other sources —
wiki, sheet, earlier rulings — instead of silently picking one.)

## Q33: Silencer rounding

Hausregeln, Schalldämpfer: "Ein Standard-Schalldämpfer senkt die initiale
Lautstärke um 1/2. Also: AK kommt auf 23, 9mm auf: 12."

AK initial loudness is 45; half is 22.5. The wiki rounds **up** to 23. The code
uses integer division and rounds **down** to 22. (9mm: 24 → 12, no difference.)

Which one? If the wiki is right, the fix is one line in `shot_noise_bonus` plus
the test.

## Q34: Distance steps in the noise examples

Hausregeln, Formel: "-2 pro 50 Meter Abstand". The 200 m examples use 4 steps
(200 / 50), which fits. The 1200 m examples use 12 steps:

- AK aus 1200 Metern: `45 (-2*12) = 21`. Per 50 m it would be 45 − 48 = −3.
- 9mm aus 1200 Metern: `24 (-2*12) = 0`. Per 50 m it would be 24 − 48 = −24.

The code follows the rule text (per 50 m). Is the rule right and the 1200 m
examples wrong, or is it −2 per 100 m?

Side note, no decision needed: the 9mm 1200 m example also writes
`(5*(6/2)) * 3 = 24` where it means `(2*(6/2)+2) * 3 = 24`.

## Q36: Naming of `AttributeValue.base` and `.actual`

Today every attribute holds two numbers:

| Field | Meaning in the code | Your word |
|---|---|---|
| `base` | value at character creation, never changes | — |
| `actual` | creation value plus permanent changes (cyberware, lifepath events, LUCK sacrificed) | "base" |

Neither is reduced by current damage; that happens in `effective_attribute`.
So when you say "base BODY", the code means `actual`. Easy to mix up in a later
ruling or a webapp label.

Proposal: rename to `starting` and `base`, so the code uses your words.
The field names are part of the save format, but no saved characters exist yet
(no load/save function), so now is the cheap moment. Rename, other names, or
leave as is?

Side note, no decision needed: the constructor is `AttributeValue::new(actual, base)`,
the opposite order to the struct fields. Fixed with the rename.

## Q37: Langsame Heilung mentions a healing roll

Regeln: "Geheilt wird ein Punkt alle zwei Tage; mit Heiler ein Punkt pro Tag."
No roll. The code does exactly that.

VorUndNachteile, Langsame Heilung: "heilt (Verletzungen) nur mit halber Rate.
d.H. er würfelt nur alle zwei Tage ob er heilt."

"Halber Rate" fits the code (1 point per 4 days without healer, per 2 days with).
But "würfelt … ob er heilt" suggests a daily roll that the base rule doesn't have.
Which is meant?

- (a) Half rate only; "würfelt" is loose wording. No change.
- (b) The morning complication check is the roll meant, and a slow healer makes it
  only every second day.
- (c) Something else.

Side note: "Heildrogen etc. wirken normal" is not modeled; there are no healing
drugs in the tool yet.
