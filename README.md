<div align="center">

<p><img src="docs/images/banner.png" alt="Seny UI. Wallpaper, widgets and a taskbar for Windows and Mac" width="100%"></p>

<p>
<a href="CHANGELOG.md"><img src="docs/images/badges/version.svg" alt="Version 1.3.0"></a>
<a href="#support"><img src="docs/images/badges/windows.svg" alt="Windows 10 and 11"></a>
<a href="#support"><img src="docs/images/badges/mac.svg" alt="macOS 12 or newer"></a>
<a href="#build"><img src="docs/images/badges/rust.svg" alt="Written in Rust"></a>
<a href="LICENSE"><img src="docs/images/badges/license.svg" alt="MIT License"></a>
<a href="#credits"><img src="docs/images/badges/studio.svg" alt="Made by BanglaIT Studio"></a>
</p>

<p>
<img src="docs/images/badges/tag-open-source.svg" alt="Fully open source">
<img src="docs/images/badges/tag-free.svg" alt="Free">
<img src="docs/images/badges/tag-no-ads.svg" alt="No ads">
<img src="docs/images/badges/tag-no-tracking.svg" alt="No tracking">
<img src="docs/images/badges/tag-no-account.svg" alt="No account">
<br>
<img src="docs/images/badges/tag-native.svg" alt="No browser engine">
<img src="docs/images/badges/tag-skins.svg" alt="Custom skins">
<img src="docs/images/badges/tag-prs.svg" alt="Pull requests welcome">
</p>

**Video wallpapers, 15 widgets, synced lyrics and a taskbar you can shape, in one small Rust program.**

This is the `mac` branch, the home of the Mac version. The Windows version is made from [`main`](../../tree/main).

<p>
<a href="../../releases/latest"><img src="docs/images/badges/download.svg" alt="Download for Windows"></a>
<a href="../../releases"><img src="docs/images/badges/download-mac.svg" alt="Download for Mac"></a>
<a href="docs/SKINS.md"><img src="docs/images/badges/skins.svg" alt="Make a skin"></a>
</p>

[Features](#features) · [Taskbar](#taskbar) · [Widgets](#widgets) · [Install](#install) · [Make a skin](#skins) · [Build](#build) · [Credits](#credits)

</div>

<p><img src="docs/images/desktop.jpg" alt="A desktop with Seny UI: clock, weekday, calendar, Spotify with glowing lyrics, system gauges and the mini taskbar over an aurora wallpaper" width="100%"></p>

<a id="features"></a>

## <img src="docs/images/icons/widgets.svg" width="30" align="top" alt=""> Features

<table>
<tr>
<td width="50%" valign="top">

### <img src="docs/images/icons/wallpaper.svg" width="26" align="top" alt=""> Wallpaper

Pictures, GIFs and videos behind your desktop icons. Videos pause by themselves behind full-size windows.

</td>
<td width="50%" valign="top">

### <img src="docs/images/icons/widgets.svg" width="26" align="top" alt=""> Widgets

15 designs drawn for Seny UI. Each one has its own colours, fonts, size and switches.

</td>
</tr>
<tr>
<td valign="top">

### <img src="docs/images/icons/taskbar.svg" width="26" align="top" alt=""> Taskbar

A bar, floating bubbles, a mini pill or only the icons. On any edge, and hidden until you point at it if you like.

</td>
<td valign="top">

### <img src="docs/images/icons/music.svg" width="26" align="top" alt=""> Music and lyrics

Controls for Spotify and other players, with the current line of the song glowing underneath.

</td>
</tr>
<tr>
<td valign="top">

### <img src="docs/images/icons/quick.svg" width="26" align="top" alt=""> One quick button

Wi-Fi, volume, brightness and background apps in a single panel. On Windows also Bluetooth and a volume for each app.

</td>
<td valign="top">

### <img src="docs/images/icons/skins.svg" width="26" align="top" alt=""> Skins

A widget is one text file. Write your own, and Seny UI picks up every change two seconds after you save.

</td>
</tr>
</table>

<a id="taskbar"></a>

## <img src="docs/images/icons/taskbar.svg" width="30" align="top" alt=""> Taskbar

<p><img src="docs/images/taskbar.webp" alt="The taskbar styles popping up one after another as the pointer reaches the bottom edge" width="100%"></p>

| Style | Looks like |
| :-- | :-- |
| **Bar** <br> Glass across the screen | <img src="docs/images/style-bar.jpg" alt="Bar style"> |
| **Bubbles** <br> Every icon in its own | <img src="docs/images/style-bubbles.jpg" alt="Bubbles style"> |
| **Invisible** <br> Icons on the wallpaper | <img src="docs/images/style-invisible.jpg" alt="Invisible style"> |
| **Mini** <br> As wide as its icons | <img src="docs/images/style-mini-dark.jpg" alt="Mini style, dark"> |
| **Mini, light** <br> The same in white | <img src="docs/images/style-mini-light.jpg" alt="Mini style, light"> |

Every style can sit on any edge, stay hidden until you point at it, and take your own colour, brightness, opacity and blur. Start, search, apps, now playing, Wi-Fi, clock and date each have a switch.

<a id="widgets"></a>

## <img src="docs/images/icons/widgets.svg" width="30" align="top" alt=""> Widgets

<p><img src="docs/images/widgets.jpg" alt="All 15 widgets: Duality, Daybreak, Horizon, Nocturne, Redline, Side A, Departures, Verse, Mixtape, Almanac, Tide, Orrery, In Words, Yearfield and Tategaki" width="100%"></p>

<details>
<summary><b>What each widget shows</b></summary>
<br>

| Widget | Shows |
| :-- | :-- |
| 🔵 **Duality** | Hours in the light, minutes in the dark, with colour leaking down the seam |
| 🔵 **Daybreak** | The weekday fills with light from midnight to midnight |
| 🔵 **Departures** | Day, date and time on a station board |
| 🔵 **Orrery** | Hour, minute and second orbit the Seny star |
| 🔵 **In Words** | The time the way you would say it |
| 🔵 **Tide** | The clock stands on the water and the music moves its reflection |
| 🟢 **Almanac** | This month at a glance, today set in reverse |
| 🟢 **Yearfield** | One dot for every day of the year, the star is today |
| 🟢 **Tategaki** | Date and time brushed top to bottom |
| 🔴 **Nocturne** | Spotify controls with the lyrics glowing underneath |
| 🔴 **Verse** | Only the words, large, the current line lit |
| 🔴 **Side A** | A record that spins with the track |
| 🔴 **Mixtape** | The tape winds from one reel to the other as the song plays |
| 🟠 **Redline** | Processor on the rev counter, memory on the fuel gauge |
| 🟡 **Horizon** | Today's sun from sunrise to sunset, with the weather below it |

🔵 Clock &nbsp; 🟢 Calendar &nbsp; 🔴 Music &nbsp; 🟠 System &nbsp; 🟡 Weather

</details>

## <img src="docs/images/icons/settings.svg" width="30" align="top" alt=""> Settings

<table>
<tr>
<td width="50%"><img src="docs/images/panel-wallpaper.jpg" alt="Wallpaper settings"></td>
<td width="50%"><img src="docs/images/panel-taskbar.jpg" alt="Taskbar settings"></td>
</tr>
<tr>
<td align="center"><b>Wallpaper</b><br>Pictures and videos, fit, darkness, speed and sound</td>
<td align="center"><b>Taskbar</b><br>Shape, edge, colour, brightness, opacity and blur</td>
</tr>
<tr>
<td width="50%"><img src="docs/images/panel-widget.jpg" alt="Widget editor"></td>
<td width="50%"><img src="docs/images/panel-quick.jpg" alt="Quick panel with sound, Wi-Fi and background apps"></td>
</tr>
<tr>
<td align="center"><b>Widget editor</b><br>A live preview above every option</td>
<td align="center"><b>Quick panel</b><br>Network, sound, brightness and background apps</td>
</tr>
</table>

<a id="install"></a>

## <img src="docs/images/icons/install.svg" width="30" align="top" alt=""> Install

### Windows

1. Download the zip from the [Windows release](../../releases/latest) and extract it.
2. Open `install.bat` and answer five short questions.
3. Click the star on the taskbar, or press <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>S</kbd>, to open the settings.

> [!IMPORTANT]
> Extract the whole zip first. `install.bat` cannot find the app from inside the zip.

> [!WARNING]
> Windows may say it does not know the publisher, because Seny UI is not signed with a paid certificate. Choose **More info**, then **Run anyway**. You can also [build it yourself](#build).

> [!TIP]
> Updating works the same way: open the new `install.bat` and it keeps your settings. No administrator rights needed.

To remove Seny UI, open `uninstall.bat` or use Windows Settings, Apps. The normal Windows taskbar and wallpaper come back.

### Mac

1. Download the `.dmg` from the [Mac release](../../releases), open it and drag Seny UI into Applications. One file for Apple silicon and Intel.
2. Open Seny UI. macOS will say it could not check the app. Choose **Done**.
3. Open **System Settings**, **Privacy & Security**, scroll down and choose **Open Anyway** beside Seny UI. On macOS 14 and older, right-click the app and choose **Open** instead.
4. Click the star in the bar or in the menu bar, or press <kbd>Control</kbd> + <kbd>Option</kbd> + <kbd>S</kbd>, to open the settings.

> [!WARNING]
> macOS asks because Seny UI is not signed with a paid Apple certificate. You only do this once per version, and you can also [build it yourself](#build).

> [!TIP]
> The Dock hides while the Seny bar shows, and comes back with your own settings when you quit. Prefer the Dock? Choose it under **Bar**, **Show**.

macOS may ask three things. Say no to any of them and the rest still works:

| It asks to | Because |
| :-- | :-- |
| Control Spotify or Music | To show the song, pause it and skip it |
| Record system audio | Some widgets move with the sound, on macOS 14.2 and newer. Nothing is recorded or sent |
| Use Accessibility | Only for the search button, which presses <kbd>Command</kbd> + <kbd>Space</kbd> for you |

To remove Seny UI, quit it from the star in the menu bar and move it to the Bin.

## <img src="docs/images/icons/use.svg" width="30" align="top" alt=""> Everyday use

| Do this | To get this |
| :-- | :-- |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>S</kbd>, on a Mac <kbd>Control</kbd> + <kbd>Option</kbd> + <kbd>S</kbd>, or the star | Settings |
| Click the Wi-Fi and sound icons | Quick panel. On the mini bar, right-click the bar |
| Drag a widget | Moves it, and it snaps near edges and the middle |
| Right-click a widget | Customise, lock, keep above windows, remove |
| Right-click an app | Pin, close, or switch between its windows |
| Scroll over the sound icon or a music widget | Volume |

> [!NOTE]
> Spotify needs no login in Seny UI. Play a song in the Spotify app and it shows up. On a Mac, Apple Music works too.

<a id="skins"></a>

## <img src="docs/images/icons/skins.svg" width="30" align="top" alt=""> Make a skin

This is a complete widget. Save it as `skins\hello\skin.toml` in `%APPDATA%\Seny UI`, or on a Mac in `~/Library/Application Support/Seny UI`, and add it under **Widgets**.

```toml
[skin]
name = "Hello clock"
author = "You"
group = "Clock"
width = 380
height = 150

[[option]]
id = "ink"
label = "Colour"
type = "color"
default = "#E6F4FF"

[[layer]]
type = "glass"
w = "w"
h = "h"
radius = 24

[[layer]]
type = "text"
text = "{hh}:{mm}"
x = 28
y = 24
size = 60
font = "Michroma"
color = "{ink}"

[[layer]]
type = "bar"
x = 30
y = 114
w = "w - 60"
h = 6
radius = 3
value = "day_fraction"
color = "#2FBF84"
track = "#E6F4FF22"
```

<p><img src="docs/images/hello-clock.png" alt="The widget from the code above: a glass card with the time and a green bar for how much of the day has passed" width="476"></p>

Skins are safe to share, because they can only do so much:

```diff
+ Draw text, shapes, pictures, graphs and lyrics
+ React to time, music, weather and system load
+ Open web links, Spotify and Windows settings when clicked
- Start programs or run commands
- Load pictures from outside their own folder
```

Every layer, value and function is in the **[skin guide](docs/SKINS.md)**.

<a id="support"></a>

## <img src="docs/images/icons/support.svg" width="30" align="top" alt=""> What works where

| | Where | State |
| :-: | :-- | :-- |
| 🟢 | **Windows 11**: widgets, settings, mini taskbar, Spotify, lyrics | Seen working on a real PC |
| 🟡 | **Windows 11 24H2 and later**: wallpaper behind the icons | New drawing method since 1.1.1, tested on a copy of that desktop |
| 🟡 | **Windows 10, 64-bit** | Built for it, reports welcome |
| 🟡 | **Weather, Wi-Fi, Bluetooth, brightness, several displays** | Built in, reports welcome |
| 🟡 | **macOS 12 and newer**, Apple silicon and Intel | New in 1.3.0. Every release starts on a real Mac and has to pass its checks first, reports welcome |
| 🔴 | **32-bit Windows** | Not supported |

🟢 confirmed &nbsp; 🟡 should work, tell us how it goes &nbsp; 🔴 not supported

If you try one of the yellow rows, please [open an issue](../../issues/new/choose) and say how it went.

<details>
<summary><b>What is different on a Mac</b></summary>
<br>

- The bar shows one icon per app, like the Dock. A click brings the app to the front, a second click hides it.
- Windows do not stop at the bar, because macOS keeps that for the Dock. **On hover** works well here.
- Videos have to be MP4 or MOV, and a GIF shows its first picture.
- macOS has one volume for all apps, and leaves the choice of Wi-Fi network and Bluetooth to System Settings.
- An app in full screen has its own Space, so the bar and widgets are not there.

</details>

<a id="privacy"></a>

## <img src="docs/images/icons/privacy.svg" width="30" align="top" alt=""> Privacy

No account, no ads, no usage tracking. Seny UI contacts these services, and only for these features:

| Service | Receives | Turn it off |
| :-- | :-- | :-- |
| [lrclib.net](https://lrclib.net) | Title, artist, album and length of the song | Settings, Music, Find lyrics |
| [Open-Meteo](https://open-meteo.com) | The city you typed and its position on the map | Leave the city empty |
| Apple's iTunes search, on a Mac | Artist and album, for the cover of an Apple Music song | Settings, Music, Spotify only |

## <img src="docs/images/icons/help.svg" width="30" align="top" alt=""> If something is wrong

<details>
<summary><b>The wallpaper does not show</b></summary>
<br>

Seny UI looks at the screen after each change and tries another way of drawing by itself, which takes a few seconds. You can also choose one under **Wallpaper**, **Method, if it stays hidden**. Still nothing? Please open an issue and attach `%APPDATA%\Seny UI\log.txt`.

</details>

<details>
<summary><b>A video shows as a still picture</b></summary>
<br>

Windows has no codec for that file. MP4 with H.264 works best. Windows N editions also need Microsoft's free Media Feature Pack.

</details>

<details>
<summary><b>A widget is red in the list</b></summary>
<br>

Its `skin.toml` has a mistake. Open the widget in the settings to read what is wrong and in which layer.

</details>

> [!CAUTION]
> If the Windows taskbar is ever missing after a crash, press <kbd>Win</kbd> + <kbd>R</kbd> and run `"%LOCALAPPDATA%\Programs\Seny UI\Seny.exe" --restore`, or sign out and in again.
>
> On a Mac, open Terminal and run `"/Applications/Seny UI.app/Contents/MacOS/Seny" --restore` to get the Dock back.

<a id="build"></a>

## <img src="docs/images/icons/build.svg" width="30" align="top" alt=""> Build it yourself

Releases are built on Linux for Windows, and these are the same steps:

```bash
sudo apt install mingw-w64 zip
rustup target add x86_64-pc-windows-gnu
bash tools/package.sh     # makes dist/Seny-UI-1.3.0.zip
```

The Mac version is built on a Mac with Xcode's command line tools:

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
bash tools/package-mac.sh     # makes dist/Seny-UI-1.3.0-mac.dmg
bash tools/rehearse-mac.sh    # the app uses itself and says what does not work
```

On Windows, `cargo build --release` with the Visual Studio C++ Build Tools should give you the same program. That route has not been tested yet.

```bash
cargo test -p seny-core                     # tests for drawing, skins and layout
bash tools/readme-images.sh                 # draws every picture on this page
```

<details>
<summary><b>How the project is laid out</b></summary>
<br>

```text
app/          the program itself, and what it needs from Windows
app/src/mac/  the same things done the Mac way
core/         drawing, skins and the settings panel. Runs anywhere
skins/        the 15 widgets, one text file each
wallpapers/   four wallpapers, made by core/examples/wallpaper.rs
assets/       fonts and their licenses
package/      install.bat, uninstall.bat, the readmes and what goes into the Mac app
tools/        packaging, badges and pictures
docs/         skin guide and the pictures on this page
```

</details>

<details>
<summary><b>How it draws</b></summary>
<br>

- Widgets, bar and panel are drawn by [tiny-skia](https://github.com/linebender/tiny-skia) and [cosmic-text](https://github.com/pop-os/cosmic-text) into see-through windows. No browser engine inside.
- Glass is a small blurred copy of the wallpaper, so it costs almost nothing while you move things.
- Videos play through Windows' own Media Foundation or Apple's AVFoundation, on the graphics card.
- On Windows 11 24H2 and later the wallpaper goes through DirectComposition, right below the desktop icons.

</details>

Ideas, fixes and skins are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md).

<a id="credits"></a>

## <img src="docs/images/icons/credits.svg" width="30" align="top" alt=""> Credits

<div align="center">

<p><br><a href="https://github.com/banglaitstudio"><img src="docs/images/badges/studio-large.svg" alt="Made by BanglaIT Studio"></a></p>

**Seny UI is designed and developed by [BanglaIT Studio](https://github.com/banglaitstudio), and fully open source**

</div>

| Thanks to | For |
| :-- | :-- |
| [Lucide](https://lucide.dev) | Icons, ISC License |
| Geist, Instrument Serif, Michroma, Shippori Mincho and more | Fonts, SIL Open Font License, listed in [assets/licenses](assets/licenses) |
| [LRCLIB](https://lrclib.net) | Synced lyrics |
| [Open-Meteo](https://open-meteo.com) | Weather data, CC BY 4.0 |
| [Lively Wallpaper](https://github.com/rocksdanister/lively) and [Rainmeter](https://www.rainmeter.net) | Showing what a desktop can be. Seny UI shares no code with either |

Released under the [MIT License](LICENSE). Spotify, Windows, macOS and Apple Music are trademarks of their owners, and Seny UI is not connected to them.

<div align="center">
<br>
<sub>© 2026 <a href="https://github.com/banglaitstudio">BanglaIT Studio</a></sub>
</div>
