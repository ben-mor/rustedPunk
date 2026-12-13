# inventory

**Code:** `src/inventory.rs` · **Depends on:** armor, weapons, `uuid`, serde · **Used by:** character, armor, weapons.

## Purpose

Holds what a character carries, with identity (UUID), weight, and persistence of
mixed item types.

## Public API

| Item | Notes |
|---|---|
| `trait InventoryItem` | `get_item() -> &Item`, `get_item_mut()`, `is_armor()` (default false), `as_any()`, `as_any_mut()`, `equals(&dyn InventoryItem)`. Requires `Display`. |
| `Item { uuid, name, amount, weight_grams, price_eb, comment }` | Plain item. `Item::new(Option<Uuid>, …)`: `None` generates a v4 uuid, `Some` is for loading. Panics on negative `amount`, `weight_grams`, `price_eb`. |
| `Inventory` | `new()`, `push(Box<dyn InventoryItem>)`, `get_item(uuid)`, `get_item_mut(uuid)`, `get_all_armor()`, `calculate_total_weight() -> i64`. |

## Design notes

- Polymorphism via `Vec<Box<dyn InventoryItem>>`. Armor and weapons **contain** an
  `Item` (composition) and expose it through `get_item()`.
- Concrete types are recovered by downcasting through `as_any()` / `as_any_mut()`.
- `Inventory` equality compares items via `equals`.
- `Debug` for `Inventory` prints only the item count (trait objects).
- `weight_grams` is the weight of one piece. Total weight sums
  `amount × weight_grams` over all items, in `i64`: a vehicle load such as
  1 000 000 000 bullets at 12 g (12 000 t) does not fit in `i32` grams.

## Persistence

`Inventory` has hand-written `Serialize`/`Deserialize` through a private tagged enum:

```toml
[[items]]
type = "ArmorItem"        # BasicItem | ArmorItem | WeaponItem
[items.data]
...
```

The `type` names are part of the saved-file format. Do not rename them.

**Adding a new item type:** implement `InventoryItem`, add a variant to
`SerializeableInventoryItem`, and extend **both** the `Serialize` and
`Deserialize` impls in this file. Add a round-trip test.

`Item` deserializes through `UncheckedItem` so negative quantities fail with a
readable error.

## Known gaps

- Inventory has no way to remove an item or iterate over all items (#53).
- Saved as part of a `Character` (see [character](character.md), Persistence).
- 7 tests.
