"""Small local launcher, and CLI entry points for inspection and bounded QA."""
from pathlib import Path
import argparse
import json
import os
import platform
import queue
import re
import sys
import threading
from . import VERSION, ipa, windows_arm
from .storage import Store, atomic_json
from .language import (LANGUAGES, LANGUAGE_CODES, active_language, issue_message,
                       language_arguments, message, selected_language)
from .profiles import ROGUELIKE, ROGUELIKE_CONFLICTS, TEST_PROFILES, selected_test_directory

HARDMODE = '--hunter-hardmode-v6'
EXPANSION = '--zalibas-expansion'
EXTRA_ARENA = '--hunter-additional-arena-fights'

MOD_OPTIONS = (
    (EXPANSION, 'expansion'),
    (ROGUELIKE, 'roguelike'),
    (HARDMODE, 'hardmode_v6'),
    ('--hunter-xp-share', 'xp_share'),
    ('--hunter-hd-textures', 'hd_textures'),
    ('--scale-hack=2', 'render_2x'),
    (EXTRA_ARENA, 'additional_arena_fights'),
    ('--hunter-no-arena-cooldown', 'arena'),
    ('--hunter-rare-dragons', 'rare'),
    ('--hunter-silver-exchange', 'exchange'),
    ('--hunter-test-save', 'full'),
    ('--hunter-level1-save', 'level1'),
    ('--hunter-triple99-save', 'triple'),
    ('--hunter-gravestone-codes', 'gravestone'),
)

def saved_mods(settings):
    mods = settings.get("mods", {})
    if not isinstance(mods, dict):
        raise ValueError('Invalid mod settings')
    if any(not isinstance(value, bool) for value in mods.values()):
        raise ValueError('Mod settings must be true or false')
    mods = mods.copy()
    if '--hunter-hardmode-v2' in mods:
        mods.setdefault(HARDMODE, mods.pop('--hunter-hardmode-v2'))
    return mods


def mod_arguments(settings):
    mods = saved_mods(settings)
    selected_test_directory(settings)
    return [flag for flag, _ in MOD_OPTIONS if mods.get(flag, False)]

FILTERS = {'Bilinear': 'bilinear', 'FSR 1.2': 'fsr', 'FSR 1.2 + RCAS': 'fsr-sharpened',
           'Anime4K CNN x2 S': 'anime4k', 'FSRCNNX x2': 'fsrcnnx'}

def graphic_settings(settings):
    mods = settings.get('mods', {})
    fresh = '--hunter-hd-textures' not in mods and 'output_filter' not in settings
    return (settings.get('output_filter', 'anime4k' if fresh else 'bilinear'),
            mods.get('--hunter-hd-textures', fresh))

def release_root():
    if getattr(sys,'frozen',False):
        return Path(sys.executable).resolve().parent
    return Path(__file__).resolve().parents[2]

def launch_game(store, executable, args, timeout):
    if sys.platform == 'linux':
        from .linux import launch
        return launch(store, executable, args, timeout)
    if windows_arm.enabled():
        return windows_arm.launch(store, executable, args, timeout=timeout)
    from .isolation import Container
    container = Container(store)
    try:
        container.prepare()
        container.probe()
        return container.launch(executable, args, timeout=timeout)
    finally:
        container.close()


def play(store, release, timeout=None, test_taps=(), capture=False):
    with store.lock():
        store.require_testing_seed()
        executable = store.stage_runtime(release)
        store.backup()
        args = ['HunterIsland.ipa','--no-error-popup','--experimental-gles2',
                '--legacy-string-unsigned-int','--legacy-deferred-texture-deletes','--landscape-left','--runtime-metrics']
        settings = store.settings()
        if settings.get('device','ipad') == 'ipad':
            args.append('--device-family=ipad')
        args.extend(language_arguments(settings))
        args.extend(mod_arguments(settings))
        output, hd = graphic_settings(settings)
        if output in FILTERS.values() and output != 'bilinear':
            args.append('--upscale=' + output)
        if hd and '--hunter-hd-textures' not in args:
            args.append('--hunter-hd-textures')
        if settings.get('integer_scaling'): args.append('--integer-scaling')
        if settings.get('fullscreen'): args.append('--fullscreen')
        origin = settings.get('expansion_origin')
        if '--zalibas-expansion' in args and ROGUELIKE not in args and origin in ('copy', 'new'):
            args.append('--expansion-' + origin + '-campaign')
        if capture:
            args.append('--capture-frames')
        for tap in test_taps:
            if not re.fullmatch(r'\d+,\d+,\d+', tap):
                raise ValueError('Invalid QA input')
            args.append('--test-tap=' + tap)
        result = launch_game(store, executable, args, timeout)
        store.backup()
        if result.get('resumed'):
            from .diagnostics import last_launch
            atomic_json(store.logs / 'last-selection.json', last_launch(store, settings))
        return result

def gui(store, release):
    import tkinter as tk
    from tkinter import filedialog, messagebox, ttk
    from . import diagnostics

    settings = store.settings()
    mod_arguments(settings)
    language = active_language(settings)
    localized = []
    root = tk.Tk()

    def text(key, **values):
        return message(language, key, **values)

    def translate(widget, key, **values):
        localized.append((widget, key, values))
        return widget

    def error_dialog(key, error):
        messagebox.showerror(text(key), issue_message(language, error), parent=root)

    easy_height = min(550, root.winfo_screenheight() - 90)
    root.geometry(f"700x{easy_height}")
    root.minsize(480, 390)
    paper, ink, accent = '#edf2f5', '#173048', '#076e69'
    root.configure(bg=paper)
    style = ttk.Style(root)
    style.theme_use('clam')
    style.configure('.', font=('Segoe UI', 10), background='white', foreground=ink)
    style.configure('Paper.TFrame', background=paper)
    style.configure('Hero.TFrame', background=ink)
    style.configure('Title.TLabel', background=ink, foreground='white', font=('Segoe UI', 21, 'bold'))
    style.configure('Version.TLabel', background=ink, foreground='#adede3', font=('Segoe UI', 9))
    style.configure('Section.TLabel', foreground=accent, font=('Segoe UI', 11, 'bold'))
    style.configure('Hint.TLabel', foreground='#465f71', font=('Segoe UI', 9))
    style.configure('TButton', padding=(12, 8), background='#e1eaf0', borderwidth=0)
    style.configure('Play.TButton', background=accent, foreground='white', font=('Segoe UI', 11, 'bold'))
    style.map('Play.TButton', background=[('disabled', '#d2dde4'), ('active', '#095955')],
              foreground=[('disabled', '#526578'), ('active', 'white')])
    style.configure('TCheckbutton', padding=(0, 4), indicatorcolor='white')
    style.map('TCheckbutton', background=[('active', '#e9f6f5')],
              foreground=[('disabled', '#607485')], indicatorcolor=[('selected', '#96ddd0')])

    footer = ttk.Frame(root, padding=(22, 12))
    footer.pack(side='bottom', fill='x')
    canvas = tk.Canvas(root, highlightthickness=0, background=paper)
    scrollbar = ttk.Scrollbar(root, orient='vertical', command=canvas.yview)
    canvas.configure(yscrollcommand=scrollbar.set)
    scrollbar.pack(side='right', fill='y')
    canvas.pack(side='left', fill='both', expand=True)
    frame = ttk.Frame(canvas, style='Paper.TFrame')
    item = canvas.create_window(0, 0, anchor='nw', window=frame)
    frame.bind('<Configure>', lambda e: canvas.configure(scrollregion=canvas.bbox('all')))
    def resize(event):
        canvas.itemconfigure(item, width=event.width)
        style.configure('TCheckbutton', wraplength=max(300, event.width - 105))
        style.configure('Hint.TLabel', wraplength=max(300, event.width - 82))
    canvas.bind('<Configure>', resize)
    root.bind('<Button-4>', lambda e: canvas.yview_scroll(-1, 'units'))
    root.bind('<Button-5>', lambda e: canvas.yview_scroll(1, 'units'))
    root.bind('<MouseWheel>', lambda e: canvas.yview_scroll(-int(e.delta/120), 'units'))
    hero = ttk.Frame(frame, style='Hero.TFrame', padding=(26, 13))
    hero.pack(fill='x')
    ttk.Label(hero, text='Hunter Island', style='Title.TLabel').pack(anchor='w')
    translate(ttk.Label(hero, style='Version.TLabel'), 'version', platform=platform.system(), version=VERSION).pack(anchor='w')

    def section(parent, key):
        card = ttk.Frame(parent, name=key, padding=(16, 11))
        card.pack(fill='x', padx=16, pady=(12, 0))
        translate(ttk.Label(card, style='Section.TLabel'), key).pack(anchor='w', pady=(0, 5))
        return card

    campaign = section(frame, 'campaign')
    display = ttk.Frame(frame, padding=(16, 10))
    display.pack(fill='x', padx=16, pady=(12, 0))
    device_names = {'iPad · 1024 × 768': 'ipad', 'iPhone · 480 × 320': 'iphone'}
    device = tk.StringVar(value=next(name for name, code in device_names.items() if code == settings.get('device','ipad')))
    translate(ttk.Label(display), 'resolution').pack(anchor='w')
    devices = ttk.Combobox(display, textvariable=device, values=list(device_names), state='readonly', width=24)
    devices.pack(anchor='w', pady=(2,8))
    output, initial_hd = graphic_settings(settings)
    filter_choice = tk.StringVar(value=next((k for k,v in FILTERS.items() if v == output), 'Bilinear'))
    integer = tk.BooleanVar(value=settings.get('integer_scaling', False))
    fullscreen = tk.BooleanVar(value=settings.get('fullscreen', False))
    preset = tk.BooleanVar(value=output == 'anime4k' and initial_hd and not integer.get())
    preset_button = translate(ttk.Checkbutton(display, variable=preset, name='recommended'), 'preset')
    preset_button.pack(anchor='w')
    disclosure = ttk.Button(frame, name='advanced')
    disclosure.pack(fill='x', padx=16, pady=(12, 8))
    advanced = ttk.Frame(frame, style='Paper.TFrame', padding=(0, 0, 0, 12))
    def toggle_advanced():
        if advanced.winfo_manager():
            advanced.pack_forget()
            height = easy_height
            canvas.yview_moveto(0)
        else:
            advanced.pack(fill='x')
            height = min(820, root.winfo_screenheight() - 90)
        root.geometry(f"{root.winfo_width()}x{height}")
        update_disclosure()
    def update_disclosure():
        label = '−  ' + text('collapse') if advanced.winfo_manager() else '+  ' + text('advanced')
        if not advanced.winfo_manager() and any(mod_values[flag].get() for flag in
                                               (*TEST_PROFILES, '--hunter-gravestone-codes')):
            label += '  ·  ' + text('tests') + '  ✓'
        disclosure.configure(text=label)
    disclosure.configure(command=toggle_advanced)
    status = tk.StringVar()
    ttk.Label(footer, textvariable=status, style='Hint.TLabel').pack(anchor='w', pady=(0, 8))
    if windows_arm.enabled():
        translate(ttk.Label(footer, style='Hint.TLabel'), 'windows_arm_mode').pack(anchor='w', pady=(0, 6))
    import_button = translate(ttk.Button(footer, name='import_ipa'), 'import')
    import_button.pack(side='left')
    start_button = translate(ttk.Button(footer, name='play', style='Play.TButton'), 'play')
    start_button.pack(side='right')
    comfort = section(advanced, 'comfort')
    graphics = section(advanced, 'graphics')
    tests = section(advanced, 'tests')
    support = section(advanced, 'diagnostics')
    translate(ttk.Label(graphics), 'output_filter').pack(anchor='w')
    filters = ttk.Combobox(graphics, textvariable=filter_choice, values=list(FILTERS), state='readonly')
    filters.pack(anchor='w', pady=(3, 6))
    translate(ttk.Label(graphics, style='Hint.TLabel'), 'filter_hint').pack(anchor='w', fill='x', pady=(0, 5))
    mod_values, boxes = {}, {}
    mod_controls = [preset_button, disclosure]
    for variable, key in [(integer,'integer_scaling'), (fullscreen,'fullscreen')]:
        box = translate(ttk.Checkbutton(graphics, variable=variable, command=lambda: save_controls()), key)
        box.pack(anchor='w')
        mod_controls.append(box)

    def update_language(config):
        nonlocal language
        language = active_language(config)
        root.title('Hunter Island · ' + text('title'))
        languages.configure(values=[text('system') if code == 'system' else label for code, label in LANGUAGES])
        languages.current(LANGUAGE_CODES.index(selected_language(config)))
        for widget, key, values in localized:
            widget.configure(text=text(key, **values))
        update_disclosure()
        update_recommendations()

    def save_language(_event):
        index = languages.current()
        if index < 0:
            return
        try:
            with store.lock():
                config = store.settings()
                config['language'] = LANGUAGE_CODES[index]
                atomic_json(store.config,config)
        except Exception as error:
            languages.current(LANGUAGE_CODES.index(selected_language(store.settings())))
            error_dialog('language_error', error)
            return
        update_language(config)
        refresh()

    saved = saved_mods(settings)
    for flag, key in MOD_OPTIONS:
        value = tk.BooleanVar(value=initial_hd if flag == '--hunter-hd-textures' else saved.get(flag, False))
        mod_values[flag] = value
        if key in ('expansion', 'roguelike', 'hardmode_v6', 'xp_share'):
            parent = campaign
        elif key in ('hd_textures', 'render_2x'):
            parent = graphics
        elif flag in TEST_PROFILES or key == 'gravestone':
            parent = tests
        else:
            parent = comfort
        control = ttk.Checkbutton(parent, variable=value, name=key, command=lambda f=flag: change_mod(f))
        control.pack(anchor='w', fill='x')
        boxes[flag] = control
        mod_controls.append(control)
    translate(ttk.Label(graphics), 'language').pack(anchor='w', pady=(12, 4))
    languages = ttk.Combobox(graphics, name='game_language', state='readonly', width=34)
    languages.pack(anchor='w')
    translate(ttk.Label(graphics, style='Hint.TLabel'), 'language_hint').pack(anchor='w', pady=(3, 0))
    languages.bind('<<ComboboxSelected>>', save_language)
    included = tk.BooleanVar(value=True)
    automatic = {HARDMODE: (ROGUELIKE, 'with_rogue'), EXTRA_ARENA: (EXPANSION, 'with_expansion')}

    def choose_test(flag):
        if mod_values[flag].get():
            for other in TEST_PROFILES:
                if other != flag:
                    mod_values[other].set(False)
    for flag in TEST_PROFILES:
        mod_values[flag].trace_add('write',lambda *_args, flag=flag:choose_test(flag))
    def update_roguelike_controls():
        enabled = mod_values[ROGUELIKE].get()
        for flag, key in MOD_OPTIONS:
            if flag in ROGUELIKE_CONFLICTS:
                if enabled:
                    mod_values[flag].set(False)
                boxes[flag].configure(state='disabled' if enabled else 'normal')
    update_roguelike_controls()
    translate(ttk.Label(tests, style='Hint.TLabel'), 'collection_hint').pack(anchor='w', pady=(6, 0))
    export_button = translate(ttk.Button(support, name='export'), 'export')
    export_button.pack(anchor='w')
    saves = tk.BooleanVar(value=False)
    save_check = translate(ttk.Checkbutton(support, name='include_save', variable=saves), 'include_save')
    save_check.pack(anchor='w', pady=8)
    translate(ttk.Label(support, style='Hint.TLabel'), 'privacy').pack(anchor='w')
    busy = False
    events = queue.Queue()
    def update_recommendations():
        for flag, key in MOD_OPTIONS:
            recommended = key in ('arena', 'expansion')
            if key == 'render_2x':
                width, height = (1024,768) if device_names[device.get()] == 'ipad' else (480,320)
                recommended = root.winfo_screenwidth() >= width*2 and root.winfo_screenheight() >= height*2
            widget = boxes[flag]
            suffix = 'developer_recommended' if recommended else None
            if flag in automatic:
                parent, hint = automatic[flag]
                active = mod_values[parent].get()
                widget.configure(variable=included if active else mod_values[flag],
                                 state='disabled' if active or busy else 'normal')
                if active:
                    suffix = hint
            widget.configure(text=text(key) + (' · ' + text(suffix) if suffix else ''))

    def choose_campaign(config):
        if mod_values[ROGUELIKE].get() or not mod_values['--zalibas-expansion'].get() or not store.needs_expansion_choice(config):
            return True
        answer = messagebox.askyesnocancel(text('expansion'), text('campaign_choice'), parent=root)
        if answer is None:
            return False
        config['expansion_origin'] = 'copy' if answer else 'new'
        return True
    def save_controls(_event=None, *, starting=False, expansion_changed=False):
        try:
            with store.lock():
                config = store.settings()
                if not choose_campaign(config):
                    mod_values['--zalibas-expansion'].set(False)
                    return False
                selected = saved_mods(config)
                for flag in mod_values:
                    if starting or flag in ('--hunter-hd-textures', '--scale-hack=2') or (expansion_changed and flag == '--zalibas-expansion'):
                        selected[flag] = mod_values[flag].get()
                config.update(device=device_names[device.get()], mods=selected,
                              output_filter=FILTERS[filter_choice.get()], integer_scaling=integer.get(),
                              fullscreen=fullscreen.get())
                atomic_json(store.config, config)
            preset.set(config['output_filter']=='anime4k' and mod_values['--hunter-hd-textures'].get() and not integer.get())
            update_recommendations()
            return True
        except Exception as error:
            error_dialog('start_error',error)
            return False
    def change_mod(flag):
        if flag == ROGUELIKE:
            update_roguelike_controls()
            update_disclosure()
            update_recommendations()
        if flag in ('--zalibas-expansion', '--hunter-hd-textures', '--scale-hack=2'):
            save_controls(expansion_changed=flag == '--zalibas-expansion')
    def apply_preset():
        filter_choice.set('Anime4K CNN x2 S' if preset.get() else 'Bilinear')
        mod_values['--hunter-hd-textures'].set(preset.get())
        if preset.get(): integer.set(False)
        save_controls()
    preset_button.configure(command=apply_preset)
    devices.bind('<<ComboboxSelected>>', save_controls)
    filters.bind('<<ComboboxSelected>>', save_controls)
    def refresh():
        game = store.settings().get('game')
        if not busy:
            status.set(text('ready', version=game['version']) if game else text('need_ipa'))
            start_button.configure(state='normal' if game else 'disabled')
    def background(action, done, error_key):
        nonlocal busy
        busy = True
        for widget in (import_button,start_button,export_button,save_check,devices,languages,filters,*mod_controls):
            widget.configure(state='disabled')
        def worker():
            try:
                events.put((done, action(), None, error_key))
            except Exception as error:
                events.put((done, None, error, error_key))
        threading.Thread(target=worker,daemon=False).start()
        # Only check the queue while an operation is pending. Idle launchers
        # need no timer and cannot leave a polling callback in a closed Tk root.
        root.after(50, poll)
    def poll():
        nonlocal busy
        try:
            done, result, error, error_key = events.get_nowait()
        except queue.Empty:
            root.after(150, poll)
        else:
            busy = False
            for widget in (import_button,start_button,export_button,save_check,*mod_controls):
                widget.configure(state='normal')
            update_roguelike_controls()
            update_recommendations()
            filters.configure(state='readonly')
            devices.configure(state='readonly')
            languages.configure(state='readonly')
            refresh()
            if error:
                error_dialog(error_key, error)
            else:
                done(result)
    def choose_ipa():
        source = filedialog.askopenfilename(title=text('choose_ipa'), filetypes=[(text('ios_app'), '*.ipa')], parent=root)
        if source:
            status.set(text('importing'))
            def imported(info):
                if info['compatibility'] != 'tested-version':
                    messagebox.showwarning(text('untested'), text('untested_body', version=info['version']), parent=root)
            background(lambda: store.import_ipa(source), imported, 'import_error')
    def start():
        if not save_controls(starting=True): return
        status.set(text('running'))
        def stopped(result):
            if result['exit_code']:
                messagebox.showwarning(text('game_closed'), text('game_error'), parent=root)
        background(lambda: play(store, release), stopped, 'start_error')
    def export():
        include = saves.get()
        # Capture *all* Tk values here. Never read widgets on the worker or
        # persist unstarted choices just to identify a diagnostics attachment.
        selection = dict(device=device_names[device.get()], language=LANGUAGE_CODES[languages.current()],
                         mods={flag: value.get() for flag, value in mod_values.items()},
                         output_filter=FILTERS[filter_choice.get()], integer_scaling=integer.get(),
                         fullscreen=fullscreen.get())
        if include:
            try:
                bundle = store.bundle_for(selection)
                diagnostics.require_checkpoint(bundle)
            except Exception as error:
                error_dialog('export_error', error)
                return
            labels = [text(key) for flag, key in MOD_OPTIONS
                      if flag in (EXPANSION, ROGUELIKE, *TEST_PROFILES) and selection['mods'][flag]]
            profile = ' + '.join(labels) if labels else text('base_campaign')
            if not messagebox.askyesno(text('save_confirm'),
                                       text('save_confirm_body', profile=profile), parent=root):
                return
        path = filedialog.asksaveasfilename(title=text('export'), defaultextension='.zip', initialfile='HunterIsland-Diagnostics.zip', filetypes=[('ZIP','*.zip')], parent=root)
        if path:
            background(lambda: diagnostics.export(store, path, include, selection=selection),
                       lambda _: messagebox.showinfo(text('saved'), text('saved_body'), parent=root),
                       'export_error')
    def close():
        if busy:
            messagebox.showinfo(text('busy'), text('busy_body'), parent=root)
        else:
            root.destroy()
    import_button.configure(command=choose_ipa)
    start_button.configure(command=start)
    export_button.configure(command=export)
    root.protocol('WM_DELETE_WINDOW',close)
    update_language(settings)
    refresh()
    root.mainloop()

def main(argv=None):
    parser = argparse.ArgumentParser(description='Local Hunter Island tester launcher')
    parser.add_argument('--data-root',type=Path,help='Use a separate local profile')
    parser.add_argument('--release-root',type=Path,help='Developer runtime package location')
    group = parser.add_mutually_exclusive_group()
    group.add_argument('--inspect-ipa',type=Path)
    group.add_argument('--import-ipa',type=Path)
    group.add_argument('--run',action='store_true')
    group.add_argument('--diagnostics',type=Path)
    parser.add_argument('--include-saves',action='store_true')
    parser.add_argument('--max-seconds',type=int,choices=range(5,601),metavar='5..600')
    parser.add_argument('--qa-tap',action='append',default=[])
    parser.add_argument('--qa-capture',action='store_true',help=argparse.SUPPRESS)
    parser.add_argument('--result-json',type=Path,help='Local CLI QA result file')
    args = parser.parse_args(argv)
    if args.inspect_ipa:
        result = ipa.inspect(args.inspect_ipa)
    else:
        data_root = args.data_root
        if data_root is None and windows_arm.enabled():
            data_root = Path(os.environ['LOCALAPPDATA']) / 'HunterIslandPreservation-Arm'
        store = Store(data_root)
        release = (args.release_root or release_root()).resolve()
        if store.root.is_relative_to(release):
            raise ValueError('User data must be outside the program directory')
        if args.import_ipa:
            result = store.import_ipa(args.import_ipa)
        elif args.run:
            result = play(store,release,args.max_seconds,args.qa_tap,args.qa_capture)
        elif args.diagnostics:
            from .diagnostics import export
            result = dict(export=str(export(store,args.diagnostics,args.include_saves)))
        else:
            gui(store,release)
            return
    if args.result_json:
        atomic_json(args.result_json,result)
    if sys.stdout:
        print(json.dumps(result,indent=2,ensure_ascii=False))

if __name__ == '__main__':
    main()
