use rusted_punk::{
    generate_nsc, Armor, ArmorStats, Attribute, Character, ConstructorAttributes, DamageType,
    Difficulty, HitZone, Item, LifepathVariant, List, RandomRoller, Skill,
};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() > 1 && args[1] == "chargen" {
        chargen_command(&args[2..]);
        return;
    }
    armor_test();
    character_test();
    skill_test();
    list_test();
    dice_test();
}

/// `cargo run -- chargen [--classic|--desaster] [--save FILE] [name] [role] [age]`
/// Rolls an NSC skeleton: valid random attributes plus lifepath (Q29).
/// `--save` also writes it as TOML (e.g. for `rusted-punk-server import`).
fn chargen_command(args: &[String]) {
    let mut args = args.to_vec();
    let save_path = match args.iter().position(|arg| arg == "--save") {
        Some(index) if index + 1 < args.len() => {
            let path = args.remove(index + 1);
            args.remove(index);
            Some(path)
        }
        Some(_) => {
            eprintln!("--save needs a file name");
            std::process::exit(2);
        }
        None => None,
    };
    let variant = if args.iter().any(|arg| arg == "--desaster") {
        LifepathVariant::Desaster
    } else {
        LifepathVariant::Classic
    };
    let positional: Vec<&String> = args.iter().filter(|arg| !arg.starts_with("--")).collect();
    let name = positional.first().map_or("NSC", |s| s.as_str()).to_string();
    let role = positional
        .get(1)
        .map_or("Ganger", |s| s.as_str())
        .to_string();
    let age = positional.get(2).and_then(|s| s.parse().ok()).unwrap_or(22);

    let mut roller = RandomRoller;
    let (character, events) = generate_nsc(name, role, age, variant, &mut roller);
    character.print();
    if let Some(path) = save_path {
        match character.save_to_file(&path) {
            Ok(()) => println!("Saved to {path}"),
            Err(e) => {
                eprintln!("cannot save to {path}: {e}");
                std::process::exit(1);
            }
        }
    }
    println!("Lifepath ({:?}):", variant);
    for event in events {
        if event.age > 0 {
            println!("  [{}] {}: {}", event.age, event.table, event.text);
        } else {
            println!("  {}: {}", event.table, event.text);
        }
    }
}

fn dice_test() {
    let mut character = Character::new(
        "Testschütze".to_string(),
        "Solo".to_string(),
        25,
        ConstructorAttributes {
            att: 5,
            mov: 6,
            coo: 5,
            emp: 5,
            luck: 5,
            int: 5,
            body: 7,
            refl: 8,
            tec: 5,
        },
    );
    character
        .skills
        .push(Skill::new("Pistole".to_string(), Attribute::Reflexes, 4, 1));

    let mut roller = RandomRoller;
    for difficulty in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard] {
        let result = character
            .check_skill("Pistole", 0, difficulty, &mut roller)
            .unwrap();
        println!(
            "Pistole vs {:?} ({}): {:?} — total {} (dice {:?})",
            difficulty, result.target, result.outcome, result.total, result.die_rolls
        );
    }
}

fn armor_test() {
    let mut leather = Armor::new(
        Item::new(
            None,
            "Leather Armor".to_string(),
            2,
            1000,
            100,
            "A simple leather armor".to_string(),
        ),
        ArmorStats {
            protection_max: 4,
            zones: vec![HitZone::Chest],
            is_hard: false,
            encumberance: 0,
        },
    );
    leather.hit(1, HitZone::Chest, DamageType::ArmorPiercing);
    leather.print();
    leather.hit(6, HitZone::Chest, DamageType::Blunt);
    leather.print();
    leather.hit(3, HitZone::Chest, DamageType::ArmorPiercing);
    leather.print();

    let mut flak_vest = Armor::new(
        Item::new(
            None,
            "Flak Vest".to_string(),
            2,
            1000,
            100,
            "Hard armor with 20 SP".to_string(),
        ),
        ArmorStats {
            protection_max: 20,
            zones: vec![
                HitZone::Chest,
                HitZone::LeftArm,
                HitZone::RightArm,
                HitZone::Vitals,
                HitZone::Stomach,
            ],
            is_hard: true,
            encumberance: 1,
        },
    );
    println!(
        "ArmorPiercing {:?}",
        flak_vest.hit(10, HitZone::Chest, DamageType::ArmorPiercing)
    );
    flak_vest.print();
    flak_vest.hit(10, HitZone::Chest, DamageType::Blunt);
    flak_vest.print();
    flak_vest.hit(30, HitZone::Chest, DamageType::Blunt);
    flak_vest.print();
    flak_vest.hit(10, HitZone::Chest, DamageType::ArmorPiercing);
    flak_vest.print();
}

fn character_test() {
    let mut cool_guy = Character::new(
        "Erwin Müller".to_string(),
        "Corporate".to_string(),
        23,
        ConstructorAttributes {
            att: 3,
            mov: 4,
            coo: 3,
            emp: 3,
            luck: 3,
            int: 10,
            body: 7,
            refl: 6,
            tec: 10,
        },
    );
    cool_guy.inventory.push(Box::new(Item::new(
        None,
        "Broomstick".to_string(),
        1,
        1500,
        0,
        "Alright you primitive Screwheads, listen up, this is my BROOMSTICK".to_string(),
    )));
    cool_guy.inventory.push(Box::new(Armor::new(
        Item::new(
            None,
            "Leather Armor".to_string(),
            2,
            1000,
            100,
            "A simple leather armor".to_string(),
        ),
        ArmorStats {
            protection_max: 4,
            zones: vec![HitZone::Chest],
            is_hard: false,
            encumberance: 0,
        },
    )));
    cool_guy.print();
    let mut roller = RandomRoller;
    cool_guy.hit(
        15,
        HitZone::Chest,
        DamageType::ArmorPiercing,
        true,
        &mut roller,
    );
    cool_guy.print();

    cool_guy.print_skills();
}

fn skill_test() {
    let skill = Skill::new("Schleichen".to_string(), Attribute::Reflexes, 2, 3);
    skill.print()
}

/// Prints a skill list through the `Display` impl of `List`.
fn list_test() {
    let v = List(vec![
        Skill::new("schleichen".to_string(), Attribute::Reflexes, 2, 3),
        Skill::new("schiesen".to_string(), Attribute::Reflexes, 4, 3),
        Skill::new("werfen".to_string(), Attribute::Reflexes, 2, 3),
        Skill::new("Erste Hilfe".to_string(), Attribute::Tech, 2, 3),
    ]);
    println!("{}", v);
}
