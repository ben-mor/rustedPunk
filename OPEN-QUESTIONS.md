# Open Questions

Standing Q&A file: Claude collects questions here so Ben can answer them in one
go; answered questions are folded into the matching manifest in docs/manifests/ (marked *(Qn)*)
and removed.

(Q1–Q35 and Q37 answered; Q31 = M7 on hold until Ben decides hosting. Standing
instruction: report any contradictions between RB5 values and other sources —
wiki, sheet, earlier rulings — instead of silently picking one.)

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

