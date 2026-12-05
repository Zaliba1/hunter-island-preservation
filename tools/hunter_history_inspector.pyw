# SPDX-License-Identifier: MPL-2.0
"""Read-only local save inspector UI. No uploads, account or stored paths."""
import argparse
import ctypes
import json
import locale
from pathlib import Path
import subprocess
import threading
import tkinter as tk
from tkinter import filedialog, messagebox, ttk


def load_text(requested=None):
    root = Path(__file__).resolve().parent
    records_path = root / 'expedition_text.json'
    if not records_path.is_file():
        records_path = root.parent / 'emulator/src/expedition_text.json'
    records = json.loads(records_path.read_text(encoding='utf-8'))
    dashboard = json.loads((root / 'hunter_dashboard_text.json').read_text(encoding='utf-8'))
    if requested is None:
        windows = getattr(ctypes, 'windll', None)
        if windows is not None:
            requested = locale.windows_locale.get(windows.kernel32.GetUserDefaultUILanguage())
        requested = requested or locale.getlocale()[0] or 'en'
    language = requested.lower().replace('-', '_').split('_')[0]
    return records.get(language, records['en']), dashboard.get(language, dashboard['en'])


def main(language=None):
    text, ui = load_text(language)
    window = tk.Tk()
    window.title(f"Hunter Island · {ui['title']}")
    window.geometry('850x700')
    frame = ttk.Frame(window, padding=18)
    frame.pack(fill='both', expand=True)
    ttk.Label(frame, text=ui['title'], font=('Segoe UI', 17, 'bold')).pack(anchor='w', pady=(0, 10))
    selections = {}
    labels = {}

    def choose(kind):
        options = dict(title=ui[kind])
        if kind == 'ipa':
            options['filetypes'] = [('IPA', '*.ipa'), ('*', '*.*')]
        path = filedialog.askopenfilename(parent=window, **options)
        if path:
            selections[kind] = path
            labels[kind].configure(text=Path(path).name)

    for kind in ('ipa', 'save'):
        row = ttk.Frame(frame)
        row.pack(fill='x', pady=4)
        ttk.Button(row, text=ui[kind], command=lambda k=kind: choose(k)).pack(side='left')
        labels[kind] = ttk.Label(row, text=ui['empty'])
        labels[kind].pack(side='left', padx=12)

    tabs = ttk.Notebook(frame)
    tabs.pack(fill='both', expand=True, pady=12)
    overview = ttk.Frame(tabs, padding=16)
    award_tab = ttk.Frame(tabs, padding=12)
    tile_tab = ttk.Frame(tabs, padding=12)
    history = ttk.Frame(tabs)
    tabs.add(overview, text=text['stats'])
    tabs.add(award_tab, text=text['heading'])
    tabs.add(tile_tab, text=ui['tiles'])
    tabs.add(history, text=ui['history'])
    summary = ttk.Label(overview, justify='left', wraplength=705, text=ui['read_prompt'])
    summary.pack(anchor='w')
    ttk.Label(award_tab, text=text['help']).pack(anchor='w', pady=(0, 7))
    achievement_frame = ttk.Frame(award_tab)
    achievement_frame.pack(fill='both', expand=True)
    achievements = ttk.Treeview(achievement_frame, columns=('achievement', 'progress', 'status'),
                                show='headings', height=11, selectmode='browse')
    columns = (('achievement', ui['milestone'], 290), ('progress', ui['progress'], 125),
               ('status', ui['status'], 150))
    for key, title, width in columns:
        achievements.heading(key, text=title)
        achievements.column(key, width=width, anchor='w' if key == 'achievement' else 'center')
    achievement_scroll = ttk.Scrollbar(achievement_frame, orient='vertical', command=achievements.yview)
    achievements.configure(yscrollcommand=achievement_scroll.set)
    achievement_scroll.pack(side='right', fill='y')
    achievements.pack(side='left', fill='both', expand=True)

    def show_condition(event):
        if event.keysym == 'Return':
            selected = achievements.focus()
        else:
            selected = achievements.identify_row(event.y)
        details = text['achievements'].get(selected)
        if details:
            name, description = details
            messagebox.showinfo(name, description, parent=window)

    achievements.bind('<ButtonRelease-1>', show_condition)
    achievements.bind('<Return>', show_condition)
    tile_tab.columnconfigure(0, weight=1)
    tile_tab.rowconfigure(0, weight=1)
    keys = ('tile', 'encounters', 'wins', 'defeats', 'retreats')
    tiles = ttk.Treeview(tile_tab, columns=keys, show='headings')
    tile_scroll = ttk.Scrollbar(tile_tab, orient='vertical', command=tiles.yview)
    tiles.configure(yscrollcommand=tile_scroll.set)
    tiles.grid(row=0, column=0, sticky='nsew')
    tile_scroll.grid(row=0, column=1, sticky='ns')
    rows = []

    def show_tiles(key='encounters', descending=True):
        for column in keys:
            tiles.heading(column, text=(ui['tile'] if column == 'tile' else text[column]),
                          command=lambda column=column: show_tiles(column, column != key or not descending))
            tiles.column(column, width=120, anchor='center')
        tiles.delete(*tiles.get_children())
        ordered = sorted(rows, key=lambda row: (row['x'], row['y']))
        if key == 'tile':
            ordered.sort(key=lambda row: (row['x'], row['y']), reverse=descending)
        else:
            ordered.sort(key=lambda row: row[key], reverse=descending)
        for row in ordered:
            tiles.insert('', 'end', values=(f"{row['x']} / {row['y']}", *(row[k] for k in keys[1:])))

    show_tiles()
    ttk.Label(history, text=ui['history_note'], wraplength=705).pack(anchor='w', padx=12, pady=9)
    result = tk.Text(history, wrap='word', font=('Consolas', 10), state='disabled')
    result.pack(fill='both', expand=True)
    report = {}

    def show(data):
        report.clear()
        report.update(data)
        stats = data.get('statistics', {})
        defeats = stats.get('defeats', {})
        overworld = stats.get('overworld', {})
        lines = []
        if defeats:
            categories = ('adventure', 'rank_tests', 'colosseum', 'high_end_teams')
            counts = '  ·  '.join(f"{ui[key]} {defeats[key] if defeats.get(key) is not None else '—'}"
                                  for key in categories)
            lines += [f"{text['defeats']}   {defeats['total']}", counts, '']
        status = overworld.get('status')
        highest_hit = stats.get('highest_single_hit')
        if highest_hit is not None:
            lines += [f"{text['hit']}   {highest_hit}", '']
        awards = overworld.get('achievements', [])
        coverage = next((row for row in awards if row['id'] == 'cartographer'), None)
        if coverage:
            lines += [f"{text['visited']}   {coverage['progress']} / {coverage['goal'] or '–'}", '']
        if status == 'tracking_active':
            tile = overworld['most_farmed_tile']
            lines += [
                f"{text['farmed']}   {tile['x']} / {tile['y']}  ·  {tile['encounters']}×",
                f"{text['encounters']} {overworld['encounters']}  ·  {text['battle_tiles']} {overworld['unique_tiles']}",
                f"{text['wins']} {overworld['wins']}  ·  {text['defeats']} {overworld['defeats']}  ·  "
                f"{text['retreats']} {overworld['retreats']}  ·  {ui['unresolved']} {overworld['without_result']}",
            ]
        elif status == 'tracking_not_started':
            lines.append(ui['untracked'])
        else:
            lines.append(text['unavailable'])
        summary.configure(text='\n'.join(lines))
        rows[:] = overworld.get('tiles', [])
        show_tiles()
        achievements.delete(*achievements.get_children())
        for achievement in awards:
            key = achievement['id']
            goal = achievement['goal']
            name = text['achievements'].get(key, [achievement['title']])[0]
            achievements.insert('', 'end', iid=key, values=(
                name, f"{achievement['progress']} / {goal if goal is not None else '–'}",
                text['unlocked'] if achievement['unlocked'] else text['in_progress'],
            ))
        tabs.select(overview)
        result.configure(state='normal')
        result.delete('1.0', 'end')
        lines = []
        for monster in data.get('owned_monsters', []):
            ident = monster['id'] or '#' + str(monster['slot'])
            sources = ', '.join(source.replace('_', ' ') for source in monster['sources'])
            lines.append(f'{monster["species"]} · {ident} · {sources}')
            for ingredient in monster['ingredients']:
                parent = ingredient['id'] or '—'
                lines.append(f'  {ingredient["species"]} · {parent}')
        result.insert('end', '\n'.join(lines + ['', json.dumps(data, ensure_ascii=False, indent=2)]))
        result.configure(state='disabled')

    def inspect():
        if set(selections) != {'ipa', 'save'}:
            messagebox.showinfo(ui['title'], ui['read_prompt'], parent=window)
            return
        here = Path(__file__).resolve().parent
        candidates = [here / 'hunter-history.exe', here.parent / 'runtime/hunter-history.exe']
        executable = next((p for p in candidates if p.is_file()), None)
        if executable is None:
            messagebox.showerror(ui['title'], ui['missing'], parent=window)
            return
        button.configure(state='disabled')
        paths = dict(selections)

        def completed(data=None, error=None):
            button.configure(state='normal')
            if error:
                messagebox.showerror(ui['bad_save'], error, parent=window)
            else:
                show(data)

        def work():
            try:
                process = subprocess.run([str(executable), '--ipa', paths['ipa'], '--save', paths['save']],
                                         capture_output=True, text=True, encoding='utf-8', timeout=60,
                                         creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0))
                if process.returncode:
                    raise ValueError(process.stderr.strip() or ui['bad_save'])
                data = json.loads(process.stdout)
                window.after(0, lambda: completed(data=data))
            except Exception as error:
                message = str(error)
                window.after(0, lambda: completed(error=message))
        threading.Thread(target=work, daemon=True).start()

    def export():
        if not report:
            return
        selected = filedialog.asksaveasfilename(parent=window, title=ui['export'],
                                               defaultextension='.json', initialfile='HunterIsland-history.json')
        if selected:
            try:
                with Path(selected).open('x', encoding='utf-8') as stream:
                    json.dump(report, stream, indent=2)
            except Exception as error:
                messagebox.showerror(ui['bad_export'], str(error), parent=window)

    row = ttk.Frame(frame)
    row.pack(fill='x')
    button = ttk.Button(row, text=ui['inspect'], command=inspect)
    button.pack(side='left')
    ttk.Button(row, text=ui['export'], command=export).pack(side='left', padx=8)
    ttk.Label(frame, text=ui['privacy'],
              wraplength=730).pack(anchor='w', pady=(12, 0))
    window.mainloop()


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--language', choices=['de', 'en', 'es', 'fr', 'it', 'ja'])
    main(parser.parse_args().language)
