"""Chapez desktop launcher. Build with build_launcher.py."""
from pathlib import Path
import contextlib
import ctypes
import io
import json
import os
import queue
import re
import sys
import threading
import tkinter as tk
import traceback

import start_timur_offline
import portable_runtime

PORTABLE = portable_runtime.payload().is_file()
BASE = portable_runtime.home() if PORTABLE else Path(r"C:\altbuild")
BASE.mkdir(parents=True, exist_ok=True)
PREFS = BASE / "launcher-settings.json"
BG = "#090d16"
CARD = "#131b2b"
TEXT = "#f1f5ff"
MUTED = "#91a0b9"
ACCENT = "#b4f272"


class Launcher(tk.Tk):
    def __init__(self):
        super().__init__()
        self.tk.call("tk", "scaling", 96 / 72)
        self.title("Chapez • Launcher")
        self.geometry("960x600")
        self.resizable(False, False)
        self.configure(bg=BG)
        self.messages = queue.Queue()
        self.busy = False
        icon = getattr(sys, "_MEIPASS", str(BASE))
        try:
            self.iconbitmap(str(Path(icon) / "chapez.ico"))
        except tk.TclError:
            pass
        canvas = tk.Canvas(self, width=960, height=600, bg=BG, highlightthickness=0)
        canvas.place(x=0, y=0)
        for row in range(90, 540, 24):
            for column in range(24, 528, 24):
                canvas.create_oval(column, row, column+2, row+2, fill="#1b2637", outline="")
        canvas.create_rectangle(0, 0, 960, 3, fill=ACCENT, outline="")
        canvas.create_text(42, 42, text="C /", fill=ACCENT, font=("Segoe UI", 24, "bold"), anchor="w")
        canvas.create_text(104, 42, text="CHAPEZ", fill=TEXT, font=("Segoe UI", 16, "bold"), anchor="w")
        canvas.create_oval(789, 37, 797, 45, fill=ACCENT, outline="")
        canvas.create_text(918, 42, text="HORIZON 26.3", fill=MUTED, font=("Segoe UI", 10), anchor="e")
        canvas.create_line(42, 80, 918, 80, fill="#202d40")
        canvas.create_rectangle(42, 110, 245, 137, fill="#203022", outline="")
        canvas.create_text(54, 123, text="ТВОЁ НОВОЕ ПРИКЛЮЧЕНИЕ", fill=ACCENT, font=("Segoe UI", 9, "bold"), anchor="w")
        canvas.create_text(40, 212, text="Твой мир.\nТвой Chapez.", fill=TEXT, font=("Segoe UI", 42, "bold"), anchor="w")
        canvas.create_text(44, 317, text="Знакомые блоки. Новые возможности.\nВыбери ник — и отправляйся в игру.", fill=MUTED, font=("Segoe UI", 12), anchor="w", width=440)
        # Isometric blocks, drawn locally so the EXE needs no remote artwork.
        def cube(x, y, size, top, left, right):
            half = size / 2
            canvas.create_polygon(x, y, x+size, y-half, x+2*size, y, x+size, y+half, fill=top, outline=BG, width=2)
            canvas.create_polygon(x, y, x+size, y+half, x+size, y+size*1.5, x, y+size, fill=left, outline=BG, width=2)
            canvas.create_polygon(x+size, y+half, x+2*size, y, x+2*size, y+size, x+size, y+size*1.5, fill=right, outline=BG, width=2)
        canvas.create_oval(69, 468, 425, 515, fill="#101a24", outline="")
        cube(80, 435, 49, "#526343", "#28362b", "#364938")
        cube(178, 435, 49, "#83aa55", "#3c5936", "#557741")
        cube(129, 362, 49, "#b4f272", "#597f42", "#83b654")
        cube(276, 435, 49, "#40516c", "#1c2b40", "#2b3c55")
        canvas.create_polygon(560, 110, 898, 110, 918, 130, 918, 498, 898, 518, 560, 518, 540, 498, 540, 130, fill=CARD, outline="#29364a", smooth=True, splinesteps=20)
        canvas.create_text(570, 153, text="Готов к игре?", fill=TEXT, font=("Segoe UI", 24, "bold"), anchor="w")
        canvas.create_text(570, 192, text="Твоё приключение начинается здесь.", fill=MUTED, font=("Segoe UI", 10), anchor="w")
        canvas.create_text(570, 242, text="НИКНЕЙМ", fill=MUTED, font=("Segoe UI", 9, "bold"), anchor="w")
        saved = "player"
        try:
            saved = json.loads(PREFS.read_text(encoding="utf-8")).get("name", saved)
        except (OSError, ValueError, AttributeError):
            pass
        self.name = tk.StringVar(value=saved if isinstance(saved, str) else "player")
        self.entry = tk.Entry(self, textvariable=self.name, font=("Segoe UI", 18), bg="#0c1422", fg=TEXT,
                              insertbackground=ACCENT, relief="flat", highlightthickness=1,
                              highlightbackground="#30445f", highlightcolor=ACCENT)
        self.entry.place(x=570, y=264, width=318, height=52)
        canvas.create_text(570, 336, text="1–16 латинских букв, цифр или _", fill=MUTED, font=("Segoe UI", 9), anchor="w")
        self.play = tk.Button(self, text="ИГРАТЬ   →", command=self.launch, font=("Segoe UI", 14, "bold"),
                              bg=ACCENT, fg="#192512", activebackground="#cbff96", activeforeground="#192512",
                              relief="flat", bd=0, cursor="hand2", disabledforeground="#41665b")
        self.play.place(x=570, y=370, width=318, height=56)
        self.play.bind("<Enter>", lambda _: self.play.configure(bg="#cbff96"))
        self.play.bind("<Leave>", lambda _: self.play.configure(bg=ACCENT))
        self.status = tk.Label(self, text="Готов к запуску", bg=CARD, fg=MUTED, font=("Segoe UI", 10),
                               anchor="nw", justify="left", wraplength=318)
        self.status.place(x=570, y=444, width=318, height=60)
        canvas.create_line(42, 546, 918, 546, fill="#202d40")
        canvas.create_text(44, 573, text="CHAPEZ  /  HORIZON", fill=MUTED, font=("Segoe UI", 9), anchor="w")
        folder = tk.Label(self, text="Папка игры  ↗", bg=BG, fg=ACCENT, cursor="hand2", font=("Segoe UI", 10))
        folder.place(x=799, y=560)
        folder.bind("<Button-1>", lambda _: self.open_folder())
        self.bind("<Return>", lambda _: self.launch())
        self.protocol("WM_DELETE_WINDOW", self.close)
        self.entry.focus_set()
        self.after(100, self.drain)

    def open_folder(self):
        game = BASE / 'game' if PORTABLE else start_timur_offline.GAME
        game.mkdir(exist_ok=True)
        os.startfile(game)

    def launch(self):
        if self.busy:
            return
        name = self.name.get().strip()
        if not re.fullmatch(r"[A-Za-z0-9_]{1,16}", name):
            self.status.configure(text="Ник: 1–16 латинских букв, цифр или _", fg="#ff9999")
            self.entry.focus_set()
            return
        self.name.set(name)
        self.busy = True
        self.entry.configure(state="disabled")
        self.play.configure(state="disabled", text="ЗАПУСК…")
        self.status.configure(text="Открываем твой мир…", fg=ACCENT)
        threading.Thread(target=self.worker, args=(name,), daemon=True).start()

    def worker(self, name):
        output = io.StringIO()
        try:
            with contextlib.redirect_stdout(output), contextlib.redirect_stderr(output):
                if PORTABLE:
                    portable_runtime.launch(name, lambda text: self.messages.put((None, text)))
                else:
                    start_timur_offline.main(["--name", name])
            PREFS.write_text(json.dumps({"name": name}, ensure_ascii=False), encoding="utf-8")
            self.messages.put((True, "Клиент запускается. Хорошей игры!"))
        except Exception as exc:
            detail = traceback.format_exc()
            (BASE / "launcher-error.log").write_text(output.getvalue() + detail, encoding="utf-8")
            message = str(exc)
            if "already running" in message:
                message = "Игра уже запущена. Закрой её перед новым запуском."
            else:
                message = "Не удалось запустить. Подробности: launcher-error.log"
            self.messages.put((False, message))

    def drain(self):
        try:
            success, message = self.messages.get_nowait()
            if success is None:
                self.status.configure(text=message, fg=ACCENT)
                self.after(100, self.drain)
                return
            self.busy = False
            self.entry.configure(state="normal")
            self.play.configure(state="normal", text="ИГРАТЬ   →")
            self.status.configure(text=message, fg=ACCENT if success else "#ff9999")
        except queue.Empty:
            pass
        self.after(100, self.drain)

    def close(self):
        if self.busy:
            self.status.configure(text="Дождись завершения подготовки клиента…", fg=ACCENT)
            return
        self.destroy()


if __name__ == "__main__":
    ctypes.windll.user32.SetProcessDPIAware()
    app = Launcher()
    if "--autoplay" in sys.argv:
        def autoplay():
            try:
                name = json.loads(PREFS.read_text(encoding="utf-8")).get("name", "")
            except (OSError, ValueError, AttributeError):
                name = ""
            if isinstance(name, str) and re.fullmatch(r"[A-Za-z0-9_]{1,16}", name):
                app.name.set(name)
                app.launch()
        app.after(900, autoplay)
    if "--smoke-test" in sys.argv:
        def smoke():
            app.name.set("bad name!")
            app.launch()
            assert not app.busy
            app.name.set("player")
            app.lift()
            app.attributes('-topmost', True)
            app.update()
            from PIL import ImageGrab
            ImageGrab.grab((app.winfo_rootx(), app.winfo_rooty(),
                            app.winfo_rootx()+960, app.winfo_rooty()+600)).save(BASE / "launcher-preview.png")
            app.destroy()
        app.after(1200, smoke)
    app.mainloop()
