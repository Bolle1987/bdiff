<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/Bolle1987/bdiff" alt="License" /></a>
  <a href="https://github.com/Bolle1987/bdiff/releases/latest"><img src="https://img.shields.io/github/v/release/Bolle1987/bdiff" alt="Latest release" /></a>
  <a href="https://github.com/Bolle1987/bdiff/releases"><img src="https://img.shields.io/github/downloads/Bolle1987/bdiff/total" alt="Downloads" /></a>
</p>

<p align="center"><img src="docs/images/banner.svg" alt="bdiff" /></p>

[Deutsche Version ↓](#deutsch)

bdiff compares two text files line by line on Windows and shows the differences side by side or stacked.

<p align="center"><img src="docs/images/screenshot-en.png" width="640" alt="bdiff comparing two text files" /></p>

## Download

Get the latest version from [Releases](https://github.com/Bolle1987/bdiff/releases/latest). bdiff runs on Windows 10 22H2 and Windows 11 (x64).

| Package | Use |
| --- | --- |
| `bdiff-<version>-setup.exe` | Installs for the current user to `%LOCALAPPDATA%\Programs\bdiff`, no administrator rights needed. |
| `bdiff-<version>-portable.zip` | Unpack and run. Settings stay next to `bdiff.exe`. The ZIP contains an empty `portable.dat`. When updating, do not replace an existing one, because it may hold chosen storage locations. |

Both packages include the manual in English and German (`bdiff.html`).

## Features

- Marks changed, inserted, and removed lines and lists every block of changes with its line numbers.
- Jumps from one difference to the next and hides matching lines if you want.
- Ignores letter case or whitespace on request: at the start or end of a line, the amount between words, or all of it.
- Reads UTF-8, UTF-16 with a byte order mark, and Windows-1252; the encoding itself does not count as a difference.
- Checks binary files for equality only.
- Copies selected text or whole lines and opens a line in Notepad++.
- Offers to compare again when one of the files changes.
- Clips, wraps, or scrolls long lines; the font and size are adjustable.
- Checks for updates manually or automatically, verifies the signature of the version file and opens the download page on request.
- Runs installed or portable, in light or dark mode.

bdiff never changes the files it compares.

## Quick start

1. Drag both files into the window, or drop each one into its own path field to choose its side. The comparison starts when both fields contain a path.
2. Press Space for the next difference and Shift + Space for the previous one.
3. Press F to show only the differences.
4. Double-click a line to open it in Notepad++, if installed.
5. After saving, press R to read both files again.

You can also pass two file paths on the command line. "Keyboard shortcuts" in the gear menu lists all shortcuts.

For more details, see the [online manual](https://boll.digital/bdiff/manual/).

## Languages

English and German. On first start bdiff follows the Windows display language; the gear menu switches it.

## Build

Requires Rust (stable, MSVC toolchain) and the Visual C++ Build Tools with a Windows SDK.

```
cargo build --release
```

The result is `target\release\bdiff.exe`.

## Security

GitHub receives your IP address and installed version with each update check. If the signature identifies a key other than the built-in key, bdiff fetches the public key `signing-key.asc` from `raw.githubusercontent.com`. If that key verifies the signature, bdiff shows a warning with the fingerprint found on GitHub and offers no update. If automatic checks are on, a different key triggers a notification only for a newer version and at most once every 24 hours. Clicking it opens the warning instead of the download page.

Please report security issues privately as described in [SECURITY.md](SECURITY.md).

## License

GPL-3.0-only, see [LICENSE](LICENSE).

## Support

If bdiff is useful to you, you can [say thanks](https://chris-boll.de/donate).

<table><tr></tr><tr><td width="10000"></td></tr></table>

<a name="deutsch"></a>

<p align="center"><img src="docs/images/banner.svg" alt="bdiff" /></p>

bdiff vergleicht unter Windows zwei Textdateien zeilenweise und zeigt die Unterschiede nebeneinander oder untereinander.

<p align="center"><img src="docs/images/screenshot-de.png" width="640" alt="bdiff beim Vergleich zweier Textdateien" /></p>

## Download

Die neueste Version gibt es unter [Releases](https://github.com/Bolle1987/bdiff/releases/latest). bdiff läuft unter Windows 10 22H2 und Windows 11 (x64).

| Paket | Verwendung |
| --- | --- |
| `bdiff-<version>-setup.exe` | Installiert für den aktuellen Benutzer nach `%LOCALAPPDATA%\Programs\bdiff`, ohne Administratorrechte. |
| `bdiff-<version>-portable.zip` | Entpacken und starten. Die Einstellungen bleiben neben `bdiff.exe`. Das ZIP enthält eine leere `portable.dat`. Eine vorhandene beim Aktualisieren nicht ersetzen, weil darin gewählte Speicherorte stehen können. |

Beide Pakete enthalten das Handbuch auf Deutsch und Englisch (`bdiff.html`).

## Funktionen

- Kennzeichnet geänderte, eingefügte und entfernte Zeilen und führt jeden Änderungsblock mit seinen Zeilennummern in einer Liste auf.
- Springt von einem Unterschied zum nächsten und blendet gleiche Zeilen auf Wunsch aus.
- Ignoriert auf Wunsch Groß- und Kleinschreibung oder Leerzeichen: am Zeilenanfang, am Zeilenende, ihre Anzahl zwischen Wörtern oder alle.
- Liest UTF-8, UTF-16 mit Byte Order Mark und Windows-1252; die Kodierung selbst zählt nicht als Unterschied.
- Prüft Binärdateien nur auf Gleichheit.
- Kopiert markierten Text oder ganze Zeilen und öffnet eine Zeile in Notepad++.
- Bietet einen neuen Vergleich an, wenn sich eine der Dateien ändert.
- Schneidet lange Zeilen ab, bricht sie um oder scrollt sie; Schrift und Größe sind einstellbar.
- Sucht manuell oder automatisch nach Updates, prüft die Signatur der Versionsdatei und öffnet auf Wunsch die Download-Seite.
- Läuft installiert oder portabel, hell oder dunkel.

Die verglichenen Dateien verändert bdiff nie.

## Schnellstart

1. Beide Dateien ins Fenster ziehen oder jede einzeln in ihr Pfadfeld, um die Seite festzulegen. Der Vergleich startet, sobald in beiden Feldern ein Pfad steht.
2. Mit der Leertaste zum nächsten Unterschied springen, mit Umschalt + Leertaste zum vorherigen.
3. Mit F nur die Unterschiede zeigen.
4. Eine Zeile doppelt anklicken, um sie in Notepad++ zu öffnen, falls installiert.
5. Nach dem Speichern mit R beide Dateien neu einlesen.

Zwei Dateipfade lassen sich auch auf der Kommandozeile übergeben. Alle Tastenkürzel stehen im Zahnradmenü unter "Tastenkürzel".

Alles Weitere steht im [Online-Handbuch](https://boll.digital/bdiff/manual/).

## Sprachen

Deutsch und Englisch. Beim ersten Start folgt bdiff der Anzeigesprache von Windows; das Zahnradmenü schaltet um.

## Bauen

Voraussetzung: Rust (stable, MSVC-Toolchain) und die Visual C++ Build Tools mit einem Windows SDK.

```
cargo build --release
```

Das Ergebnis ist `target\release\bdiff.exe`.

## Sicherheit

Bei jeder Update-Suche sieht GitHub die IP-Adresse und die installierte Version. Nennt die Signatur einen anderen Schlüssel als den im Programm hinterlegten, ruft bdiff zusätzlich den öffentlichen Schlüssel `signing-key.asc` von `raw.githubusercontent.com` ab. Ist die Signatur mit diesem Schlüssel gültig, zeigt bdiff eine Warnung mit dem gefundenen Fingerabdruck und bietet kein Update an. Ist die automatische Suche eingeschaltet, meldet sie bei einem anderen Schlüssel nur eine neuere Version und höchstens einmal in 24 Stunden. Ein Klick öffnet die Warnung statt der Download-Seite.

Sicherheitslücken bitte vertraulich melden, wie in [SECURITY.md](SECURITY.md#sicherheit) beschrieben.

## Lizenz

GPL-3.0-only, siehe [LICENSE](LICENSE).

## Danke sagen

Wenn Ihnen bdiff hilft, können Sie [Danke sagen](https://chris-boll.de/danke).
