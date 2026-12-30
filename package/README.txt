SENY UI 1.3.0

Wallpaper, 15 widgets and a taskbar for Windows 10 and 11 (64-bit).


INSTALL

1. Extract the whole zip.
2. Open install.bat and answer five short questions.

Updating works the same way: open the new install.bat. It keeps your settings.

You do not need administrator rights. Windows may warn about an unknown publisher,
because this program is not signed with a paid certificate. In that case choose
"More info", then "Run anyway". The source code is under the MIT License:
github.com/banglaitstudio/Seny-UI


USE

Star on the taskbar     settings (also Ctrl+Alt+S, from anywhere)
Wi-Fi and sound icons   Wi-Fi, Bluetooth, volume, brightness, background apps
Drag a widget           moves it, near edges and the middle it snaps
Right-click a widget    customise, lock, keep above windows, remove
Right-click an app      pin, close, switch between its windows
Scroll over the sound icon or a music widget to change the volume


TASKBAR STYLES (settings, Taskbar)

Shape        Edge to edge, Floating, Compact, or Mini: only as wide as its icons.
             On the mini bar, right-click it for Wi-Fi, sound and brightness.
Background   Bar, Bubbles (every icon in its own bubble), or Invisible (only icons)
Visible      Always, or On hover: point at the screen edge and it pops up. Over a
             full-screen window, rest there for a moment. It also comes with Start.
Theme        Dark or Light, then Colour, Brightness, Opacity and Blur to taste
Show         switch each part on or off. Search can be off, an icon or a box.

Spotify needs no login here. Play something in the Spotify app for Windows and it
shows up. Lyrics come from lrclib.net, which receives the song's title, artist,
album and length. You can turn that off under Music.


YOUR FILES

%APPDATA%\Seny UI       settings, and the skins, wallpapers and fonts you add
"Making skins.txt" in the skins folder there explains how to write your own.


IF THE WALLPAPER DOES NOT SHOW

Seny looks at the screen after each change and tries another way of drawing by
itself, which takes a few seconds. You can also pick one: settings, Wallpaper,
Method. What happened is written to %APPDATA%\Seny UI\log.txt.


IF THE WINDOWS TASKBAR IS EVER MISSING

Run "%LOCALAPPDATA%\Programs\Seny UI\Seny.exe" --restore, or sign out and in again.


REMOVE

Open uninstall.bat, or use Windows Settings, Apps, Installed apps, Seny UI.


Seny UI is made by BanglaIT Studio, github.com/banglaitstudio. Licenses are in app\licenses.
