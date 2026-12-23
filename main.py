import datetime
import os
import sys

from PySide6.QtCore import Qt, QTimer
from PySide6.QtGui import QAction, QFont, QFontDatabase, QIcon
from PySide6.QtWidgets import QApplication, QLabel, QMenu, QSystemTrayIcon

DAYS = ("LUNES", "MARTES", "MIERCOLES", "JUEVES", "VIERNES", "SABADO", "DOMINGO")

# Resolve assets relative to the script (or the PyInstaller bundle), not the cwd.
base = getattr(sys, "_MEIPASS", os.path.dirname(os.path.abspath(__file__)))

app = QApplication(sys.argv)
app.setQuitOnLastWindowClosed(False)

font_id = QFontDatabase.addApplicationFont(os.path.join(base, "Anurati-Regular.otf"))
families = QFontDatabase.applicationFontFamilies(font_id)
if not families:
    sys.exit("winwid: could not load Anurati-Regular.otf")

icon = QIcon(os.path.join(base, "duck.ico"))
app.setWindowIcon(icon)

label = QLabel()
label.setFont(QFont(families[0], 36))
label.setStyleSheet("color: white;")
label.setAlignment(Qt.AlignCenter)
label.setWindowFlags(Qt.FramelessWindowHint | Qt.WindowStaysOnBottomHint | Qt.Tool)
label.setAttribute(Qt.WA_TranslucentBackground)
label.setAttribute(Qt.WA_TransparentForMouseEvents)
label.resize(600, 200)

timer = QTimer()
timer.setSingleShot(True)


def refresh():
    now = datetime.datetime.now()
    text = DAYS[now.weekday()]
    if label.text() != text:
        label.setText(text)
    # Sleep until midnight, capped at 1h so suspend/resume or clock changes self-correct.
    midnight = (now + datetime.timedelta(days=1)).replace(hour=0, minute=0, second=1, microsecond=0)
    timer.start(int(min((midnight - now).total_seconds(), 3600) * 1000))


timer.timeout.connect(refresh)
refresh()
label.show()

tray = QSystemTrayIcon(icon, app)
tray.setToolTip("winwid")
menu = QMenu()
menu.addAction(QAction("Salir", menu, triggered=app.quit))
tray.setContextMenu(menu)
tray.show()

sys.exit(app.exec())
