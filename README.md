# winwid

A small desktop widget for Windows that shows the current day of the week in large type, right on your wallpaper. It has no window frame, ignores mouse clicks and sits below every other window, so it never gets in the way. A tray icon lets you close it.

The days are displayed in Spanish (LUNES, MARTES, ...) using the Anurati font.

## Resource use

winwid does almost nothing while it runs. It has no polling loop: a single timer wakes it up once an hour at most, and sooner only to catch midnight. The rest of the time the process is idle. The only dependency is PySide6, and only its widgets module is used.

## Running from source

Requires Python 3.9 or newer on Windows.

```
pip install -r requirements.txt
python main.py
```

To quit, right-click the duck icon in the system tray and choose "Salir".

## Building an executable

```
pip install pyinstaller
pyinstaller --onefile --noconsole --name winwid --icon duck.ico ^
  --add-data "Anurati-Regular.otf;." --add-data "duck.ico;." main.py
```

The result is in `dist/winwid.exe`. To start it with Windows, put a shortcut to it in `shell:startup`.

## Customizing

Size, font size and colour are set near the top of `main.py` (`label.resize`, `QFont(..., 36)` and the `color` in the stylesheet). To change the language, edit the `DAYS` tuple.
