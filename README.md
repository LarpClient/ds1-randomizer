# Dark Souls Remastered Randomizer (Larp edition)

Randomizer przedmiotów, wrogów, bossów i mgieł do **Dark Souls Remastered** (Steam, Windows).
**Jeden plik exe.** Nic nie instalujesz i niczego nie dobierasz: ustawiasz opcje, klikasz **RANDOMIZUJ**, potem **GRAJ**.

### [⬇ Pobierz DS1-Randomizer.exe](../../releases/latest/download/DS1-Randomizer.exe)

**[Strona projektu](https://larpclient.github.io/ds1-randomizer/)**

> Wersja wczesna. Pliki są sprawdzane automatycznymi testami, ale nie każda walka i nie każda
> kombinacja opcji została przegrana w grze. Jeśli coś się posypie, [zgłoś to](../../issues) z seedem.

![Okno aplikacji](docs/items.png)

**English:** the app and the [website](https://larpclient.github.io/ds1-randomizer/) have an EN button. Download the exe above, run it, click RANDOMIZE, then PLAY. Offline only.

## Jak zacząć

1. Zamknij grę i przełącz Steama w **tryb offline**.
2. Pobierz exe, wrzuć do osobnego folderu (obok zapisze ustawienia i kopie save'ów) i uruchom.
   Exe nie jest podpisane, więc Windows może pokazać ostrzeżenie SmartScreen.
3. Apka sama szuka gry w bibliotekach Steam. Jeśli nie znajdzie, wklej ścieżkę do folderu `DARK SOULS REMASTERED`.
4. Wybierz preset (Chill, Normalny, Chaos) albo ustaw opcje po swojemu.
5. Kliknij **RANDOMIZUJ**, potem **GRAJ** i zacznij nową postać.

Żeby wrócić do zwykłej gry, kliknij **Przywróć oryginał**.

**Graj tylko offline.** Granie online na zmienionych plikach grozi banem.

## Funkcje

**Przedmioty**
- Znajdźki, nagrody z bossów, dropy i sklepy
- Klucze: na miejscu, tylko między sobą albo gdziekolwiek
- Losowy ekwipunek klas, czary startowe i starting gifty
- Bronie wypadające od razu z ulepszeniem
- Losowy asortyment i ceny w sklepach (strzały i naprawa zostają)
- Losowe dusze bossów: z duszy zrobisz inną broń
- Tabelka „Kto co daje” przy losowych dropach
- Licznik śmierci i czasów walk z bossami na nakładce, z podsumowaniem po Gwynie (do włączenia w zakładce WIĘCEJ; licznik jeszcze niesprawdzony w prawdziwej grze)

**Wrogowie i bossowie**
- Zwykli wrogowie z całej gry albo tylko z tej samej mapy
- Bossowie zamieniają się arenami (11 bezpieczniejszych albo 25 walk), także z DLC
- Skalowanie, łatwi pierwsi bossowie, pilnowanie rozmiarów

![Zakładka wrogów](docs/enemies.png)

**Fogwalle:** białe mgły połączone w pary teleportami, z bezpiecznikiem przed zablokowaniem gry.

**Ułatwienia:** brak wymagań, zawsze light roll, niezniszczalne bronie, tanie ulepszenia, mnożnik dusz.

**Dodatkowo**
- Czarna lista bossów, wrogów i broni
- Seedy, kod do wysłania znajomemu, własne presety
- Podgląd i szukajka z podpowiedziami, gdzie co leży
- Automatyczna kopia save'a przed każdą randomizacją
- **Tracker** w grze: nakładka z pokonanymi bossami i znalezionymi kluczami
  (F8 lista, F9 róg, F10 zamknij)

![Tracker](docs/tracker.png)

**Od 1.1.0**
- **Losowe miejsce startu:** po Azylu lądujesz przy ognisku w Undead Burg, przy Andre albo w Darkroot Garden
- **Losowi kupcy i kowale:** Andre, Vamos, Ingward i kupcowa zamieniają się miejscami (ich głosy mogą być ciche)
- **Ścieżka przejścia:** kolejność kluczy i bossów odsłaniana po kroku
- **Tracker dla OBS:** to samo w zwykłym oknie
- **Aktualizacje** z GitHuba jednym kliknięciem (sprawdzanie można wyłączyć w zakładce Więcej)
- Historia seedów, przycisk „Zgłoś błąd”, ostrzeżenie o innych modach
- Język angielski

## Warto wiedzieć

- Bed of Chaos, Four Kings, Ceaseless Discharge i mgły bossów zostają bez zmian.
- Wrogowie z zaplanowanymi zasadzkami (budzeni własną animacją) i Broken Pendant zostają na swoich miejscach.
- Jeśli gra wywala się przy ładowaniu mapy, wyłącz **Wrogowie z całej gry** albo **Efekty na obcych mapach**.
- Grę uruchamiaj ze Steama albo przyciskiem GRAJ, nie przez launcher innego moda.
- Ten sam seed daje ten sam wynik tylko przy tej samej wersji apki i tych samych opcjach.
- Jeśli trackera nie widać, ustaw grę w trybie okienkowym.

## Budowanie ze źródeł

```
cargo build --release
```

Testy działają na kopii plików gry (`<gra>` to folder gry, `<folder>` pusty folder roboczy):

```
cargo test --release --lib
cargo run --release --example verify -- <gra> <folder>
cargo run --release --example verify_bosses -- <gra> <folder>
cargo run --release --example verify_fog -- <gra> <folder>
cargo run --release --example verify_extras -- <gra> <folder>
cargo run --release --example verify_fuzz -- <gra> <folder> 40
cargo build --release --example DarkSoulsRemastered
cargo run --release --example verify_tracker -- <gra>
cargo run --release --example verify_loot -- <gra>
```

## Podziękowania

Sposób czytania postępu z pamięci gry pochodzi z [DSR-Gadget](https://github.com/JKAnderson/DSR-Gadget) (JKAnderson).

Nieoficjalny projekt fanowski, niezwiązany z FromSoftware ani Bandai Namco. Nie zawiera plików gry;
potrzebujesz własnej kopii Dark Souls Remastered.
