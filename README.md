# winwid

A small desktop widget for Windows that shows the current day of the week in large type, right on your wallpaper. It has no window frame, ignores mouse clicks and sits below every other window, so it never gets in the way. A tray icon lets you close it.

The days are displayed in Spanish (LUNES, MARTES, ...) using the Anurati font.

## Resource use

winwid does almost nothing while it runs. It has no polling loop: a single timer wakes it up once an hour at most, and sooner only to catch midnight. The rest of the time the process is idle. It uses only the Windows API through Python's standard library, with no third-party dependencies, so memory use is a few tens of MB at most.

## Download

The easiest way is to grab `winwid.exe` from the [Releases](../../releases) page and run it. No Python needed.

## Running from source

Requires Python 3.9 or newer on Windows. There is nothing to install: double-click `main.pyw`, or from a terminal:

```
pythonw main.pyw
```

To quit, right-click the duck icon in the system tray and choose "Salir".

## Building the executable

```
pip install pyinstaller
pyinstaller --onefile --noconsole --name winwid --icon duck.ico ^
  --add-data "Anurati-Regular.otf;." --add-data "duck.ico;." main.pyw
```

The result is in `dist/winwid.exe`. To start it with Windows, put a shortcut to it in `shell:startup`.

## Customizing

Window size and font size are set near the top of `main.pyw` (`WIDTH`, `HEIGHT`, `FONT_PT`). The text colour is the `SetTextColor` call, and the result is always drawn as white with soft edges. To change the language, edit the `DAYS` tuple.
