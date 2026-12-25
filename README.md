<p align="center"><img src="slike/baner.png" alt="Trickshot" width="800"></p>

# Trickshot Remaster

Nova verzija bilijarske igre **Trickshot** (Bulldog Interactive, 2003) za Linux i Windows.
Napisana je ispočetka u Rustu i crta preko Vulkana ili OpenGL-a.

> **Potreban je originalni disk ili njegova `.iso` slika.** Bez toga igra ne može da se instalira.
> Slike, zvuci i tekstovi iz originala nisu ni u kodu ni u instalerima: instaler ih uzima sa tvog diska.

**[Preuzmi instaler](../../releases/latest)** · **[Pogledaj trejler](trejler/Trickshot-trejler.mp4)**

| Glavni meni | Bilijar |
|---|---|
| ![Meni, original i remaster](slike/meni.jpg) | ![Sto za bilijar, original i remaster](slike/sto.jpg) |
| **Snuker** | **Virtuelne sobe** |
| ![Snuker, original i remaster](slike/snuker.jpg) | ![Soba, original i remaster](slike/soba.jpg) |

Na slikama je levo original, a desno varijanta Remake.

## Šta je ovo, konkretno

Original je pravljen za Windows tog doba i sliku 800×600. Ova verzija ima iste igre, sobe, turnire i protivnike, široki prikaz, igru sa prijateljima preko interneta i dodatna podešavanja slike. U instaleru biraš kako će izgledati:

| | Minimal | Remake |
|---|:---:|:---:|
| Bilijar, snuker, 9-Ball, Killer, Speed Ball, turniri, sobe | da | da |
| Široki prikaz ili originalnih 4:3, filteri, igra preko interneta | da | da |
| Slike | originalne, sa diska | uvećane 4× i očišćene |
| Internet pri instalaciji | ne treba | preuzima 47 MB |
| Grafička karta | Vulkan ili OpenGL | za instalaciju obavezno Vulkan |
| Trajanje instalacije | nekoliko sekundi | oko 2 minuta na Radeonu RX 6650 XT, na slabijim duže |
| Zauzeće | oko 32 MB | oko 110 MB |

Za Remake instaler preuzima alat za uvećavanje i dva modela projekta [Upscayl](https://github.com/upscayl/upscayl) sa njihove zvanične stranice, proverava im otisak, pravi slike na tvom računaru i na kraju briše alate.

## Instalacija

**Windows:** pokreni `Trickshot-1.2.0-Windows.exe` i pokaži mu disk ili `.iso`. Instaler nije potpisan, pa Windows može da prikaže upozorenje; otisak fajla je u `SHA256.txt`.

**Linux** (x86-64, glibc 2.34 ili noviji, za Remake 2.35):

```bash
chmod +x Trickshot-1.2.0-Linux.run && ./Trickshot-1.2.0-Linux.run
```

Administratorska prava nisu potrebna. Instaler radi i bez prozora: `--silent --original PUTANJA --edition minimal|remake`, uz `--dir FOLDER`, `--no-desktop` i `--no-shortcuts`. Podržano je izdanje iz 2003. koje je objavio Phoenix Games; za drugo izdanje instaler kaže da ga ne poznaje.

### Šta je provereno

- Linux: obe varijante, prekid usred instalacije i uklanjanje, na CachyOS-u. Na Ubuntuu 22.04 samo instaliranje i uklanjanje Minimal varijante, bez pokretanja igre.
- Windows: obe varijante, ali kroz Wine, **ne na pravom Windowsu**.
- Igra preko interneta: **nije isprobana između dve različite kućne mreže**.

## Igra preko interneta

Meni Online. "Create Room" pravi sobu i kod; ostali izaberu "Join Room" i unesu kod. Domaćin bira igru, ko je za stolom
i može da ukloni igrača. Do 8 ljudi u sobi; oni koji ne igraju gledaju. T otvara razgovor za stolom. Speed Ball nije u ponudi.

Nema servera: igrači se nalaze preko javne BitTorrent DHT mreže i zatim šalju podatke direktno, šifrovano ključem iz koda.
Svi u sobi, i neki računari DHT mreže, mogu da vide tvoju IP adresu. Ako veza ne uspe, neka sobu napravi drugi igrač.

## Ekran i slika

- Options > Display: široko, originalno 4:3 ili 4:3 razvučeno; prozor, Vulkan/OpenGL, kvalitet, VSync, broj slika.
- Options > Picture: sjaj, tamni uglovi, zrno, oštrina, stari monitor, filteri (i za daltoniste), boje, tragovi kugli, prašina.
- Desni klik na podešavanje vraća na prethodnu vrednost. F12 snima sliku u Pictures/Trickshot.

## Komande

- Miš: nišan. Levi klik: udarac. Točkić ili strelice gore/dole: snaga.
- Strelice levo/desno: fino pomeranje nišana.
- Klik na belu kuglu na levoj ploči: rotacija (desni klik je vraća na sredinu). Luk pored nje: nagib štapa.
- Bela kugla se prevlači mišem kad je u ruci. U vežbi se prevlače sve, a desni klik sklanja kuglu.
- F1–F4: ponavljanje udarca (1/1, 1/2, 1/4, 1/8). F5/F6: čuvanje i učitavanje udarca.
- Esc: meni; partija čeka pod "Return to Game". F11: ceo ekran ili prozor.
- Meniji: strelice gore/dole i Enter.
- `--opengl` ili `--vulkan` bira grafiku, `--window` pokreće u prozoru, `--mute` bez zvuka.

Četiri načina udarca (Natural, Instant, Catapult, Virtual) biraju se u Options > Dynamics.

## Muzika

Igra nema muziku. Original ju je puštao kao audio staze sa CD-a, a njih nema ni na slici diska ni u fajlovima igre,
pa su izbačene i opcije za muziku. Zvučni efekti su originalni.

## Prevođenje iz koda

```bash
cargo build --release
```

Treba Rust, a na Linuxu i `libasound` i `libwayland-client` sa razvojnim fajlovima. Igri treba folder `data`, koji se pravi sa tvog diska:

```bash
cargo run --release --example data minimal Trickshot.iso data
```

Tada rade i `cargo run --release` i svi testovi: `cargo test --release`, bez prozora i zvuka. `./install.sh Trickshot.iso remake` prevodi i odmah instalira. Oba instalera pravi `tools/release.sh`, u Dockeru; u njih ne ulazi ništa iz foldera `data`.

- `src/sim`: fizika, pravila i računarski igrači, provereni prema originalnom kodu
- `src/play.rs`: jedna partija za stolom; `src/app.rs`: meniji; `src/club.rs`: sobe, turniri i napredak
- `src/gfx.rs`, `src/scene.rs`: crtanje; `src/audio.rs`: zvuk; `src/net`: veza između igrača
- `src/disc.rs`: čitanje originalnog diska; `src/remaster.rs`, `src/tools.rs`: pravljenje grafike; `src/setup.rs`: instaler

## Prava i zasluge

- **Original:** © Bulldog Interactive, izdavač Phoenix Games, 2003. Ovo je ljubiteljska i besplatna verzija, nije povezana sa njima i oni je nisu odobrili. Ime, izgled i sadržaj sa slika i iz trejlera su njihovi. Ako ste nosilac prava i nešto vam smeta, otvorite [issue](../../issues).
- **Kod i slike instalera:** autor zadržava prava dok ne izabere licencu. Rađeno uz pomoć veštačke inteligencije (Claude).
- **Upscayl:** alat je pod licencom AGPL-3.0. Nije deo ovog projekta niti instalera; preuzima se od autora.
- **Slova:** Saira Condensed i Liberation Sans (SIL OFL). Licence slova i Rust biblioteka su u [THIRD-PARTY.txt](THIRD-PARTY.txt).

## In English

An unofficial, from-scratch Rust remaster of the 2003 pool and snooker game Trickshot for Linux and Windows, with widescreen, online rooms and picture options. **You need the original disc or its ISO**: nothing from the original is in the code or the installers. The installer offers *Minimal* (original pictures straight from your disc) and *Remake* (downloads Upscayl's upscaler and enlarges them on your PC). The game and the installer are in English.
