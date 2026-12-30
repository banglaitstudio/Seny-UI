# <img src="images/icons/skins.svg" width="34" align="top" alt=""> Making skins

A skin is a folder with one text file called `skin.toml`, plus any pictures it uses:

```text
%APPDATA%\Seny UI\skins\my-skin\skin.toml
```

Seny UI notices new and changed skins by itself, about two seconds after you save. Open the settings, **Widgets**, and your skin is in the list.

> [!TIP]
> The quickest start: open any widget in the settings and press **Copy skin**. You get your own copy, opened in your text editor.

To share a skin, zip its folder. Others add it under **Widgets**, **Add skin**.

**On this page:** [First skin](#first) · [Options](#options) · [Values](#values) · [Layers](#layers) · [Actions](#actions) · [Data](#data) · [Functions](#functions) · [Mistakes](#mistakes)

<a id="first"></a>

## A small complete skin

```toml
[skin]
name = "Hello clock"
author = "You"
group = "Clock"            # Clock, Music, Calendar, System or Weather
about = "One line shown in the list"
width = 300
height = 110
fps = 1                    # redraws per second, up to 60

[[option]]                 # becomes a control in the settings
id = "ink"
label = "Colour"
type = "color"
default = "#E6F4FF"

[[layer]]                  # drawn from the top of the file to the bottom
type = "text"
text = "{hh}:{mm}"
x = 20
y = 24
size = 64
font = "Michroma"
color = "{ink}"
```

<a id="options"></a>

## Options

| Type | What people get | Fields |
| :-- | :-- | :-- |
| `color` | Colour picker | `default = "#RRGGBB"` or `"#RRGGBBAA"` |
| `font` | List of all fonts | `default = "Geist"` |
| `toggle` | Switch | `default = true` |
| `number` | Slider | `min`, `max`, `step`, `unit` |
| `text` | Text box | |
| `choice` | List | `choices = ["left", "right"]` |

<a id="values"></a>

## Values

- Numbers are plain, `x = 20`, or a calculation in quotes, `x = "w / 2 - 10"`.
- Text can hold calculations in braces: `text = "{round(cpu * 100)}%"`.
- Any text property is one whole calculation if it starts with `=`:

```toml
color = "=cpu > 0.8 ? '#F2513F' : ink"
```

Calculations know `+ - * / % ^`, `< > <= >= == !=`, `&& || !` and `test ? a : b`.

<a id="layers"></a>

## Layers

| Type | Properties | Good to know |
| :-- | :-- | :-- |
| `text` | `text x y w size font weight italic color align valign spacing lines line_height fit glow glow_color glow_size shade stroke` | `fit = 1` shrinks long text to `w`, `stroke` draws hollow letters, `glow` and `shade` run from 0 to 1 |
| `rect` | `x y w h radius fill fill2 angle stroke stroke_color` | `fill2` makes a gradient |
| `glass` | `x y w h radius fill edge` | Frosted wallpaper behind it |
| `circle` | `cx cy r fill stroke stroke_color` | |
| `arc` | `cx cy r start sweep width color track value round` | Ring gauges |
| `line` | `x1 y1 x2 y2 width color round` | |
| `ray` | `cx cy angle r1 r2 width color round` | Clock hands and dial marks |
| `bar` | `x y w h value color track radius` | |
| `image` | `src x y w h radius` | `src = "cover"` is the album art |
| `icon` | `name x y size color stroke style` | `style = "solid"` fills it |
| `path` | `d x y scale fill stroke stroke_color` | SVG path data |
| `lyrics` | `x y w h size line_height before after align font color dim glow glow_color` | |
| `spectrum` | `x y w h bars gap color style` | `style` is `bars`, `mirror`, `hang`, `wave` or `radial` |
| `graph` | `x y w h source color fill width` | `source` is `"cpu"` or `"down"` |
| `hit` | `x y w h action` | An invisible button |

`align` takes `left`, `center` or `right`. `valign` takes `top`, `middle` or `bottom`.

Every layer also takes:

| Property | What it does |
| :-- | :-- |
| `show` | Draws only when true, `show = "playing && hover > 0.5"` |
| `opacity` | 0 to 1 |
| `rotate` | Degrees, around the middle or `pivot_x` and `pivot_y` |
| `clip` | `clip = ["0", "0", "w / 2", "h"]` |
| `repeat` | Draws the layer many times, `i` counts from 0 |
| `id` | Later layers can use `name.x`, `name.y`, `name.w`, `name.h`, `name.x2` and `name.y2` |
| `action` | What a click does, see below |

<a id="actions"></a>

## Actions

```text
play_pause  next  prev  seek  shuffle  repeat  volume  mute  open_player
open:https://example.com       also spotify: and ms-settings: links
```

Add `scroll = "volume"` under `[skin]` to change the volume with the mouse wheel.

```diff
- Skins cannot start programs or run commands
+ That keeps skins from strangers safe
```

<a id="data"></a>

## What you can show

| Group | Names |
| :-- | :-- |
| 🔵 **Time** | `hh mm ss ampm hour hour12 hour24 minute second seconds h24 weekday weekday_short weekday_index day month month_name month_short month_start month_days year year_day year_days week day_fraction minute_of_day time_words` |
| 🟠 **Computer** | `cpu ram ram_used ram_total disk disk_free net_down net_up net_down_text net_up_text uptime uptime_text battery charging has_battery volume muted user` |
| 🔴 **Music** | `title artist album player playing has_media progress position duration position_text duration_text remaining_text shuffle repeat_mode lyric lyric_prev lyric_next has_lyrics level bass band(i, count)` |
| 🟡 **Weather** | `temp feels temp_hi temp_lo weather weather_icon humidity wind city sunrise sunset sunrise_text sunset_text has_weather` |
| 🟢 **Widget** | `w h hover clock`, and the `id` of every option. `clock` is seconds since start, for motion |

`cpu`, `ram`, `disk`, `battery`, `volume`, `progress` and `band()` run from 0 to 1. `{time:%H:%M}` takes any strftime pattern.

<a id="functions"></a>

## Functions

| For | Functions |
| :-- | :-- |
| Numbers | `min max clamp(x, low, high) abs floor ceil round sqrt sin cos lerp(a, b, t) smooth(from, to, x) rnd(i) noise(x)`. Angles are in degrees |
| Text | `upper lower len char(text, i) cut(text, n) pad(n, 2) fix(n, digits) pick(i, 'a\|b\|c') kanji(n) day_kanji(0)` |
| Colour | `alpha(color, 0.5) mix(color, color, t)` |

<a id="mistakes"></a>

## When something is wrong

A skin with a mistake shows its name in red in the list. Open it to read what is wrong and in which layer. Icon names come from [lucide.dev](https://lucide.dev), and a selection is included.

<br>

[Back to Seny UI](../README.md)
