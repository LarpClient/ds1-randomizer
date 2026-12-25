//! Ścieżka przejścia: w jakiej kolejności zdobywać klucze i bić bossów.

/// (cel po polsku, po angielsku, potrzebny klucz)
pub const STEPS: [(&str, &str, Option<&str>); 12] = [
    ("Pokonaj bossa Azylu i leć do świata", "Beat the Asylum boss and leave", None),
    ("Pierwszy dzwon: arena Gargulców w Undead Parish", "First bell: the Gargoyles arena in Undead Parish", None),
    ("Otwórz drzwi do dolnego Burga", "Open the door to the Lower Undead Burg", Some("Basement Key")),
    ("Zejdź do Depths", "Get into the Depths", Some("Key to Depths")),
    ("Otwórz drogę do Blighttown", "Open the way to Blighttown", Some("Blighttown Key")),
    ("Drugi dzwon: arena Quelaag na dnie Blighttown", "Second bell: Quelaag's arena at the bottom of Blighttown", None),
    ("Przejdź Sen's Fortress i pokonaj bossa na szczycie", "Climb Sen's Fortress and beat the boss on top", None),
    ("Anor Londo: arena Ornsteina i Smougha, potem Lordvessel", "Anor Londo: Ornstein and Smough's arena, then the Lordvessel", None),
    ("Zejdź w otchłań New Londo (Four Kings)", "Enter the New Londo abyss (Four Kings)", Some("Covenant of Artorias")),
    ("Przejdź po lawie do Lost Izalith (Bed of Chaos)", "Cross the lava to Lost Izalith (Bed of Chaos)", Some("Orange Charred Ring")),
    ("Zbierz pozostałe Lord Souls: Duke's Archives i Tomb of the Giants", "Get the other Lord Souls: Duke's Archives and Tomb of the Giants", None),
    ("Kiln of the First Flame: ostatnia walka", "Kiln of the First Flame: the last fight", None),
];
