# ⛏ Burg Client

Launcher Minecrafta (Java Edition) napisany w Rust, z okienkowym interfejsem (egui).
Logowanie kontem Microsoft, profile, Fabric/Quilt/Forge/NeoForge, mody i modpacki z Modrinth, automatyczna Java.

![Przegląd profilu](docs/przeglad.png)

## Funkcje

- **Logowanie kontem Microsoft**: kod urządzenia, bez wpisywania hasła w launcherze. Tokeny odświeżają się same.
- **Konta offline**: do gry w pojedynczego gracza i w LAN pod innym nickiem. Są dostępne po dodaniu konta Microsoft.
- **Profile**: każdy ma własny folder (światy, mody, ustawienia), wersję, RAM, Javę, argumenty JVM i rozdzielczość okna. Profil można zduplikować albo zmienić mu nazwę.
- **Wszystkie wersje gry**: wydania, snapshoty, bety i alfy. Obsługuje stare wersje (np. 1.8.9) i nowe (np. 26.x).
- **Fabric, Quilt, Forge i NeoForge**: wybór loadera i jego wersji jednym kliknięciem. Forge i NeoForge instalują się ich oficjalnym instalatorem, który launcher uruchamia w tle.
- **Modrinth** w launcherze: wyszukiwanie modów, paczek zasobów i shaderów pod twoją wersję. Wymagane zależności instalują się same, a mody można aktualizować jednym przyciskiem.
- **Modpacki**: instalacja modpacka z Modrinth jednym kliknięciem albo import pliku `.mrpack`.
  Profil możesz też **wyeksportować do `.mrpack`** i wysłać znajomemu.
- **Import z oficjalnego launchera**: kopiuje światy, paczki zasobów, shadery i ustawienia z `.minecraft`. Niczego nie nadpisuje.
- **Dołączanie do serwera**: gra po starcie od razu łączy się z wybranym serwerem.
- **Zmiana skina** prosto z launchera (PNG 64×64, model Steve albo Alex).
- **Logowanie w grze**: profil z modami może wystartować bez konta, a zalogować się możesz w menu gry
  modem In-Game Account Switcher (launcher sam go doda: okno Konta → „Logowanie w grze”).
- **Burger przy nicku** (mod Burg Badge): w profilach Fabric 1.21.4 i 1.21.11 launcher sam dodaje mod, który rysuje
  burgera obok nicku nad głową i w tabeli Tab. Wyłączysz go w Ustawieniach → W grze.
- **Status na Discordzie**: „Gra w Burg Client” z ikonką burgera, co robisz i jak długo grasz.
- **Zarządzanie modami**: włączanie i wyłączanie, usuwanie, dodawanie z pliku albo **przeciągnięcie plików na okno**.
- **Automatyczna Java**: launcher pobiera od Mojanga dokładnie tę wersję Javy, której potrzebuje gra (8, 17, 21…).
- **Konsola** z logami gry na żywo (kolory, filtr, kopiowanie). Po crashu launcher podpowiada przyczynę (brak RAM, zła Java, niezgodne mody…).
- **Szybkość**: pobiera na 8 wątkach, sprawdza sumy SHA-1 i naprawia uszkodzone pliki. Pliki gry są wspólne dla wszystkich profili.
- Ciemny i jasny motyw, skalowanie interfejsu, licznik czasu gry. Wygląd w stylu burgera: każdy profil ma własną scenę z baru – kolor ściany i składniki burgera zależą od nazwy.

![Mody z Modrinth](docs/modrinth.png)

| Konsola gry | Jasny motyw |
|---|---|
| ![Konsola](docs/konsola.png) | ![Jasny motyw](docs/jasny.png) |

## Pobieranie (Windows)

Gotowy plik `BurgClient.exe` budowany jest automatycznie przy każdej zmianie:
**Actions → CI → (najnowszy przebieg) → Artifacts → BurgClient-windows** (plik .zip z `.exe` w środku).

Gdy opublikujesz wydanie (**Releases → Draft a new release**, tag np. `v0.2.0`), plik `.exe`
sam dołączy się do niego po kilku minutach.

Launcher nie wymaga instalacji. Wystarczy go uruchomić. Dane trzyma w `%APPDATA%\.burg-client\`.

> Plik nie jest podpisany certyfikatem, więc przy pierwszym uruchomieniu Windows może pokazać
> „System Windows ochronił ten komputer”. Kliknij **Więcej informacji → Uruchom mimo to**.

## Logowanie Microsoft – jednorazowa konfiguracja

Burg Client ma już wbudowany Client ID `44b2c1ae-c47b-444e-bb22-317a9cebed9d`.
Logowanie zacznie działać, gdy Mojang zatwierdzi ten identyfikator (formularz: https://aka.ms/mce-reviewappid).
Do tego czasu Xbox przechodzi, ale krok Minecrafta zwraca błąd 403.

Poniżej opis, jak zrobić własny identyfikator (np. dla forka). Microsoft wymaga, żeby każdy launcher
miał własny **Client ID**. Robi się go raz:

1. Wejdź na https://portal.azure.com i zaloguj się kontem Microsoft (potrzebne jest darmowe konto Azure).
2. Otwórz **Microsoft Entra ID → Rejestracje aplikacji (App registrations) → Nowa rejestracja**.
   - Nazwa: dowolna, np. `Burg Client`.
   - Obsługiwane typy kont: **Tylko osobiste konta Microsoft** (*Personal Microsoft accounts only*).
   - Adres przekierowania: zostaw pusty.
3. W zarejestrowanej aplikacji wejdź w **Uwierzytelnianie (Authentication)** i włącz
   **Zezwalaj na przepływy klienta publicznego (Allow public client flows)** → **Tak**. Zapisz.
4. Skopiuj **Identyfikator aplikacji (klienta)**, czyli Application (client) ID, w formacie `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`.
5. **Ważne:** Mojang musi zatwierdzić nowe aplikacje, zanim dopuści je do Minecrafta.
   Wypełnij formularz https://aka.ms/mce-reviewappid i podaj w nim swój Client ID.
   Zatwierdzenie może potrwać kilka dni. Wcześniej logowanie zakończy się komunikatem
   „Mojang nie pozwala jeszcze tej aplikacji…”.
6. W launcherze: **Ustawienia → Client ID**. Możesz go też wkleić w oknie **Konta**.

> Dla twórców: jeśli w repozytorium dodasz sekret `MCL_MSA_CLIENT_ID`
> (Settings → Secrets and variables → Actions), GitHub Actions wbuduje go w plik `.exe`
> i nikt nie będzie musiał go wpisywać.

Po zalogowaniu launcher pokazuje kod. Wpisujesz go na stronie microsoft.com/link, a resztę launcher robi sam.

## Burg Badge – burger przy nicku

Mod z katalogu `badge-mod/` (Java, Fabric Loom, Minecraft 1.21.4 i 1.21.11; wspólny kod w `common/`,
różnice między wersjami w `mc<wersja>/java/.../Compat.java`). GitHub Actions buduje go,
sprawdza w prawdziwej grze (lokalny serwer + dwóch graczy, zrzuty ekranu na gałęzi `ci-screens`)
i wbudowuje w `BurgClient.exe`. Przy starcie profilu Fabric w obsługiwanej wersji launcher kopiuje
`burg-badge.jar` do `mods` i w razie potrzeby dociąga Fabric API.

Burger przy **innych** graczach Burg Client wymaga serwera Burg (katalog `server/`, Cloudflare Workers + D1):
mod zgłasza tam gracza (serwer sprawdza w Mojang `hasJoined`, że to naprawdę on) i pyta, kto z graczy
dookoła też gra na Burg Client. Launcher przekazuje adres modowi (`-Dburgbadge.api=...`).

Serwer działa pod adresem **https://burg-badge.burgclient.workers.dev** i jest wbudowany w launcher.

### Własny serwer Burg (np. dla forka)

1. Załóż darmowe konto na https://dash.cloudflare.com i otwórz **Workers & Pages** – przy pierwszym
   wejściu wybierz nazwę subdomeny `workers.dev`. Skopiuj **Account ID** (prawa strona panelu).
2. **My Profile → API Tokens → Create Token** → szablon **Edit Cloudflare Workers**, dodaj uprawnienie
   **Account → D1 → Edit**, utwórz i skopiuj token.
3. W repozytorium GitHub: **Settings → Secrets and variables → Actions → New repository secret**:
   `CLOUDFLARE_API_TOKEN` (token) i `CLOUDFLARE_ACCOUNT_ID` (Account ID).
4. **Actions → CI → Run workflow**. Job „Serwer Burg” utworzy bazę, wdroży serwer i wpisze jego adres
   do `BurgClient.exe` (widać go w Ustawieniach → W grze → Serwer Burg).

Testy serwera: `cd server && npm ci && npm test` (lokalny runtime Workers i atrapa Mojang).

## Discord – „Gra w Burg Client”

Launcher pokazuje na Discordzie twój status, np. **Gra w Burg Client**, z obrazkiem burgera:
„W menu launchera”, a w trakcie gry „Gra w Minecraft 1.21.4 · Fabric · profil …” z licznikiem czasu.
Launcher ma już wbudowaną aplikację Discord „Burg Client” (Application ID `1582054703175311463`),
więc wystarczy mieć włączony Discord na komputerze. Poniższe kroki są potrzebne tylko dla forka.
Discord wymaga do tego jednorazowo założonej aplikacji:

1. Wejdź na https://discord.com/developers/applications → **New Application** → nazwa **Burg Client**.
   Ta nazwa pojawi się na Discordzie jako „Gra w Burg Client”.
2. W **General Information** wgraj ikonę aplikacji: plik `assets/discord-burger.png`.
   Skopiuj stamtąd **Application ID** (same cyfry).
3. W **Rich Presence → Art Assets** kliknij **Add Image(s)**, wgraj `assets/discord-burger.png`
   i nazwij obrazek dokładnie **burger**. Zapisz. Discord potrzebuje do kilkunastu minut, żeby obrazek zaczął działać.
4. W launcherze: **Ustawienia → Discord → Application ID**. Możesz też dodać sekret repozytorium
   `MCL_DISCORD_APP_ID`, a wtedy GitHub wbuduje ID w plik `.exe`.
5. W Discordzie (aplikacja na komputer): **Ustawienia → Prywatność aktywności → Udostępniaj wykrytą aktywność** musi być włączone.

Status działa z aplikacją Discord na komputerze (nie z przeglądarką). Możesz go wyłączyć w Ustawieniach launchera.

## Jak zbudować samemu

1. Zainstaluj Rusta: https://rustup.rs (na Windows zgódź się na *Visual Studio Build Tools*).
2. W folderze projektu uruchom `zbuduj.bat` albo wpisz:
   ```
   cargo build --release
   ```
3. Gotowy program: `target\release\BurgClient.exe`.

Działa też na Linuksie i macOS (`cargo run --release`).

## Gdzie są pliki

| Folder w `%APPDATA%\.burg-client\` | Zawartość |
|---|---|
| `instances\<profil>\minecraft` | światy, mody, paczki zasobów, shadery, `options.txt` |
| `versions`, `libraries`, `assets` | pliki gry (wspólne dla profili) |
| `runtimes` | Java pobrana od Mojanga |
| `accounts.json`, `settings.json` | konta i ustawienia launchera |

`accounts.json` zawiera tokeny logowania, więc nie udostępniaj go nikomu.

## Rozwiązywanie problemów

| Objaw | Co zrobić |
|---|---|
| Gra nie startuje, w konsoli `OutOfMemoryError` | Zwiększ RAM w profilu (Przegląd → Java i pamięć). |
| `UnsupportedClassVersionError` | Wyczyść pole „Java” w profilu: launcher dobierze właściwą wersję. |
| Mody się gryzą / „Incompatible mods” | Wyłącz ostatnio dodane mody w zakładce „Mody i zasoby”, sprawdź konsolę. |
| Instalacja Forge/NeoForge się nie udała | Log instalatora jest w `%APPDATA%\.burg-client\logs\`. Spróbuj innej wersji loadera. |
| Uszkodzone pliki po przerwanym pobieraniu | Przegląd → Zarządzanie → **Napraw pliki gry**. |
| „Mojang nie pozwala jeszcze tej aplikacji…” | Twój Client ID czeka na akceptację (punkt 5 powyżej). |
| „To konto nie ma kupionego Minecraft” | Kup grę na minecraft.net albo zaloguj się kontem, na którym jest. |

## Dla programistów

```
src/
  lib.rs          rdzeń bez GUI (testowalny)
  net.rs          klient HTTP + adresy serwerów (podmieniane w testach)
  manifest.rs     typy JSON Mojanga, reguły system/architektura
  version.rs      scalanie wersji (inheritsFrom) – Fabric/Quilt
  install.rs      instalacja: klient, biblioteki, natywne, zasoby, Java
  downloader.rs   równoległe pobieranie z SHA-1, limitami czasu i ponawianiem
  loaders.rs      Fabric / Quilt (meta API), wspólny typ loadera
  forge.rs        Forge / NeoForge (lista wersji, oficjalny instalator w tle)
  modpack.rs      modpacki .mrpack: instalacja, import, eksport
  update.rs       sprawdzanie nowszej wersji launchera
  auth.rs         Microsoft → Xbox → XSTS → Minecraft, konta offline
  launch.rs       składanie komendy Javy
  game.rs         proces gry, logi na żywo, diagnoza crashy
  mods.rs         lokalne mody / paczki / shadery (odczyt fabric.mod.json itp.)
  modrinth.rs     wyszukiwanie, instalacja z zależnościami, aktualizacje
  instance.rs     profile
  settings.rs     ustawienia
  discord.rs      status na Discordzie (Rich Presence) w osobnym wątku
  ui/             interfejs egui (zakładki, okna, motyw)
tests/
  e2e_mock.rs     pełny scenariusz na lokalnym serwerze udającym Mojanga, Fabric, Forge,
                  Modrinth i Microsoft (instalacja, logowanie, start, mody, modpacki, skin)
  real_network.rs prawdziwe serwery: instalacja i uruchomienie kilku wersji gry
examples/
  mock_server.rs  fałszywe serwery do ręcznych testów GUI (MCL_MOCK_BASE=...)
```

- `cargo test`: testy jednostkowe i end-to-end (bez internetu).
- `cargo test --release --test real_network -- --ignored --nocapture`: prawdziwa instalacja i uruchomienie gry.
- CI (GitHub Actions) uruchamia wszystkie testy na Linuksie i Windows, instaluje i uruchamia
  Minecrafta 1.21.4, 1.8.9, najnowszą wersję, Fabric, Quilt, Forge i NeoForge, instaluje prawdziwy
  modpack z Modrinth, a potem buduje `BurgClient.exe` (do pobrania w Artifacts).
  Opublikowanie wydania (Releases → Draft a new release) automatycznie dołącza do niego plik `.exe`.

Ręczny test GUI bez internetu:

```
cargo run --example mock_server /tmp/adres
MCL_MOCK_BASE=$(cat /tmp/adres) cargo run
```

---

Czcionki: [Inter](https://rsms.me/inter/) i [Press Start 2P](https://fonts.google.com/specimen/Press+Start+2P) – licencja SIL Open Font License (pliki licencji w `assets/fonts`).

Projekt nie jest powiązany z Mojang Studios ani Microsoftem. Minecraft jest znakiem towarowym Mojang Synergies AB.
