# Rust MC Launcher

Prosty launcher Minecrafta (Java Edition) napisany w Rust, z interfejsem okienkowym (egui).

## Co potrafi (wersja 0.1)

- Pobiera listę wszystkich wersji od Mojanga (wydania, a po zaznaczeniu też snapshoty i stare wersje).
- Pozwala tworzyć **profile**. Każdy profil ma własną wersję, folder gry (światy, mody, ustawienia), ilość RAM, opcjonalną ścieżkę do Javy i argumenty JVM.
- Pobiera całą grę: klienta, biblioteki, zasoby i **odpowiednią Javę od Mojanga**, więc nie musisz instalować Javy samodzielnie. Pobiera na 8 wątkach i sprawdza sumy SHA-1.
- Rozpakowuje biblioteki natywne i obsługuje zarówno nowe, jak i stare wersje (np. 1.8.9).
- Pliki gry są wspólne dla profili. Ta sama wersja nie pobiera się dwa razy.

**Jeszcze nie ma:** logowania kontem Microsoft, dlatego przycisk „Graj” jest na razie wyłączony.
Kod uruchamiania gry jest już gotowy i przetestowany (`src/launch.rs`). Po dodaniu logowania
wystarczy podpiąć go pod przycisk.

## Jak zbudować na Windows

1. Zainstaluj Rusta: pobierz `rustup-init.exe` ze strony https://rustup.rs i uruchom go.
   Jeśli instalator zaproponuje doinstalowanie *Visual Studio Build Tools*, zgódź się (to potrzebne).
2. Rozpakuj ten folder w dowolnym miejscu.
3. Kliknij dwukrotnie **`zbuduj.bat`** albo wpisz w terminalu w tym folderze:
   ```
   cargo build --release
   ```
   Pierwsza kompilacja trwa kilka minut.
4. Gotowy program: `target\release\mc_launcher.exe` (`zbuduj.bat` kopiuje go też obok siebie).

## Gdzie są pliki

`%APPDATA%\.rust-mc-launcher\`

| Folder | Zawartość |
|---|---|
| `instances\<profil>\minecraft` | Twoje światy, mody, resourcepacki, `options.txt` |
| `versions`, `libraries`, `assets` | Pliki gry (wspólne dla profili) |
| `runtimes` | Java pobrana od Mojanga |

## Budowa kodu

| Plik | Zadanie |
|---|---|
| `src/main.rs` | Interfejs (egui) |
| `src/manifest.rs` | Typy JSON Mojanga i reguły system/architektura |
| `src/downloader.rs` | Równoległe pobieranie z weryfikacją SHA-1 |
| `src/install.rs` | Instalacja wersji, natywnych bibliotek i Javy |
| `src/instance.rs` | Profile |
| `src/launch.rs` | Składanie komendy uruchamiającej grę |

Testy: `cargo test`
