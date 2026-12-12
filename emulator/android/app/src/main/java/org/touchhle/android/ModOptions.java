/* SPDX-License-Identifier: MPL-2.0 */
package org.touchhle.android;

import android.content.Context;
import android.content.SharedPreferences;
import android.widget.CheckBox;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.util.List;

/** Optional rules for the locally imported Hunter Island game. */
final class ModOptions {
    private static final String ROGUELIKE = "--hunter-roguelike";
    private static final String HARDMODE = "--hunter-hardmode-v6";
    private static final String ARENA = "--hunter-additional-arena-fights";
    private static final String[][] OPTIONS = {
        {"--zalibas-expansion", "Zalibas Expansion"},
        {ROGUELIKE, "Roguelike (separate campaign, Hardmode V6)"},
        {HARDMODE, "Hardmode V6 for Hunter, story and arena battles"},
        {"--hunter-xp-share", "Exp. Share (up to 25% for reserves)"},
        {"--hunter-rare-dragons", "Find rare starter dragons more often (5% per wild battle)"},
        {"--hunter-silver-exchange", "Exchange silver for gold (50:1)"},
        {"--hunter-no-arena-cooldown", "Skip the 12-hour arena wait"},
        {ARENA, "Additional Arena Fights (Hardmode V6)"},
        {"--hunter-test-save", "Full collection and resources (separate save copy)"},
        {"--hunter-level1-save", "New game with all monsters at level 1"},
        {"--hunter-triple99-save", "New game with 3 of each monster, level 99, rank S"},
        {"--hunter-gravestone-codes", "Gravestone codes in Orlen (Monsterpedia 1–360)"},
    };

    private static final String[][] PROFILES = {
        {"--hunter-test-save", "pockettrend.hunterisland-test-v1"},
        {"--hunter-level1-save", "pockettrend.hunterisland-level1-v1"},
        {"--hunter-triple99-save", "pockettrend.hunterisland-triple99-v1"},
    };

    private ModOptions() {}

    private static boolean conflictsWithRoguelike(String flag) {
        switch (flag) {
            case "--hunter-rare-dragons":
            case "--hunter-silver-exchange":
            case "--hunter-gravestone-codes":
            case "--hunter-test-save":
            case "--hunter-level1-save":
            case "--hunter-triple99-save":
                return true;
            default:
                return false;
        }
    }

    static String selectedProfile(Context context) {
        SharedPreferences p=preferences(context);
        if (p.getBoolean(ROGUELIKE, false)) {
            for (String[] option : OPTIONS) {
                if (conflictsWithRoguelike(option[0]) && p.getBoolean(option[0], false)) {
                    throw new IllegalStateException("Roguelike cannot be combined with resource or collection mods.");
                }
            }
            return campaignProfile(context);
        }
        String selected=IpaInspector.BUNDLE;
        for (String[] profile : PROFILES) if(p.getBoolean(profile[0],false)) {
            if(!selected.equals(IpaInspector.BUNDLE))throw new IllegalStateException("Choose only one testing collection");
            selected=profile[1];
        }
        return selected + (p.getBoolean("--zalibas-expansion",false) ? "-expansion" : "");
    }

    static String campaignProfile(Context context) {
        SharedPreferences prefs = preferences(context);
        return IpaInspector.BUNDLE + (prefs.getBoolean(ROGUELIKE, false) ? "-roguelike-v1" : "")
            + (prefs.getBoolean("--zalibas-expansion", false) ? "-expansion" : "");
    }

    static void requireTestingSeed(Context context) throws java.io.IOException {
        String selected=selectedProfile(context);
        if (!selected.equals("pockettrend.hunterisland-test-v1") && !selected.equals("pockettrend.hunterisland-test-v1-expansion")) return;
        java.io.File external=context.getExternalFilesDir(null);
        if(external==null) throw new java.io.IOException("Save storage is unavailable");
        java.io.File parent=new java.io.File(external,"touchHLE_sandbox");
        if(new java.io.File(parent,selected+"/test-profile.json").isFile()) return;
        java.io.File[] slots=new java.io.File(parent,IpaInspector.BUNDLE+(selected.endsWith("-expansion") ? "-expansion" : "")+"/Documents").listFiles();
        if(slots!=null) for(java.io.File slot:slots) {
            if(!slot.isDirectory() || !slot.getName().matches("saves[0-9]+")) continue;
            java.io.File[] saves=slot.listFiles();
            if(saves!=null) for(java.io.File save:saves) if(save.isFile() && save.getName().matches("sv_[0-9]+")) return;
        }
        if (selected.endsWith("-expansion") && "copy".equals(preferences(context).getString("expansionOrigin", "")) && hasCheckpoint(new java.io.File(parent,IpaInspector.BUNDLE))) return;
        throw new java.io.IOException("Save a normal game once before creating a full collection copy.");
    }

    private static boolean hasCheckpoint(java.io.File profile) {
        java.io.File[] slots = new java.io.File(profile, "Documents").listFiles();
        if (slots == null) return false;
        for (java.io.File slot : slots) {
            if (!slot.getName().matches("saves[0-9]+")) continue;
            java.io.File[] saves = slot.listFiles(file -> file.isFile() && file.getName().matches("sv_[0-9]+"));
            if (saves != null && saves.length > 0) return true;
        }
        return false;
    }
    static void chooseCampaign(Context context, Runnable accept, Runnable cancel) {
        if (preferences(context).getBoolean(ROGUELIKE, false)) { accept.run(); return; }
        java.io.File external = context.getExternalFilesDir(null);
        if (external == null) { cancel.run(); return; }
        java.io.File parent = new java.io.File(external, "touchHLE_sandbox");
        java.io.File expansion = new java.io.File(parent, IpaInspector.BUNDLE + "-expansion");
        SharedPreferences p = preferences(context);
        if (p.contains("expansionOrigin") || new java.io.File(expansion, ".campaign-origin-v1").exists()
                || hasCheckpoint(expansion) || !hasCheckpoint(new java.io.File(parent, IpaInspector.BUNDLE))) {
            accept.run(); return;
        }
        new android.app.AlertDialog.Builder(context).setTitle("Start Zalibas Expansion")
            .setMessage("Copy your original campaign into a separate Expansion save, or start a new campaign?")
            .setPositiveButton("Copy campaign", (d,w) -> { p.edit().putString("expansionOrigin","copy").apply(); accept.run(); })
            .setNegativeButton("Start new", (d,w) -> { p.edit().putString("expansionOrigin","new").apply(); accept.run(); })
            .setNeutralButton("Cancel", (d,w) -> cancel.run()).setOnCancelListener(d -> cancel.run()).show();
    }

    private static void section(Context context, LinearLayout parent, String title) {
        TextView heading = new TextView(context);
        int gap = Math.round(8 * context.getResources().getDisplayMetrics().density);
        heading.setPadding(0, 2 * gap, 0, gap);
        heading.setTextSize(17);
        heading.setTypeface(null, android.graphics.Typeface.BOLD);
        heading.setText(title);
        parent.addView(heading);
    }

    private static boolean selected(SharedPreferences preferences, String flag) {
        return preferences.getBoolean(flag, HARDMODE.equals(flag)
                && preferences.getBoolean("--hunter-hardmode-v2", false));
    }

    static void addControls(Context context, LinearLayout campaign, LinearLayout advanced) {
        section(context, campaign, "Campaign and difficulty");
        LinearLayout parent = campaign;
        SharedPreferences preferences = preferences(context);
        java.util.Map<String,CheckBox> boxes=new java.util.HashMap<>();
        for (String[] option : OPTIONS) {
            String flag = option[0];
            if (flag.equals("--hunter-rare-dragons")) {
                parent = advanced;
                section(context, parent, "Arena and convenience");
            } else if (flag.equals("--hunter-test-save")) {
                section(context, parent, "Test saves and codes");
            }
            CheckBox checkbox = new CheckBox(context);
            if (flag.equals("--hunter-additional-arena-fights")) {
                checkbox.setText(R.string.additional_arena_fights);
            } else {
                checkbox.setText(option[1] + (flag.equals("--zalibas-expansion") || flag.equals("--hunter-no-arena-cooldown") ? " · Recommended by the developer" : ""));
            }
            checkbox.setTag(checkbox.getText());
            checkbox.setChecked(selected(preferences, flag));
            boxes.put(flag,checkbox);
            checkbox.setOnCheckedChangeListener((button, checked) -> {
                // Automatic checkmarks must never overwrite the standalone preference.
                if (!button.isEnabled() && (HARDMODE.equals(flag) || ARENA.equals(flag))) return;
                if (checked && flag.equals("--zalibas-expansion")) {
                    chooseCampaign(context, () -> {
                        preferences.edit().putBoolean(flag, true).apply();
                        syncRoguelikeControls(boxes, preferences);
                    }, () -> checkbox.setChecked(false));
                    return;
                }
                if(checked) for(String[] profile:PROFILES) if(profile[0].equals(flag)) {
                    for(String[] other:PROFILES) if(!other[0].equals(flag)) {
                        preferences.edit().putBoolean(other[0],false).apply();
                        if(boxes.containsKey(other[0]))boxes.get(other[0]).setChecked(false);
                    }
                }
                preferences.edit().putBoolean(flag,checked).apply();
                if (flag.equals(ROGUELIKE) || flag.equals("--zalibas-expansion")) syncRoguelikeControls(boxes, preferences);
            });
            parent.addView(checkbox);
        }
        syncRoguelikeControls(boxes, preferences);
        TextView explanation = new TextView(context);
        explanation.setText("Each collection has its own saves. Leave all three unchecked to use your normal saves. Level 1 and level 99 starts have no bonus resources.");
        advanced.addView(explanation);
        section(context, advanced, "Saves and diagnostics");
    }

    private static void syncRoguelikeControls(java.util.Map<String,CheckBox> boxes, SharedPreferences preferences) {
        boolean enabled = preferences.getBoolean(ROGUELIKE, false);
        for (java.util.Map.Entry<String,CheckBox> entry : boxes.entrySet()) {
            if (!conflictsWithRoguelike(entry.getKey())) continue;
            if (enabled) entry.getValue().setChecked(false);
            entry.getValue().setEnabled(!enabled);
        }
        included(boxes.get(HARDMODE), enabled, selected(preferences, HARDMODE), "Included in Roguelike");
        included(boxes.get(ARENA), selected(preferences, "--zalibas-expansion"),
                selected(preferences, ARENA), "Included in the Expansion");
    }

    private static void included(CheckBox box, boolean active, boolean manual, String hint) {
        box.setEnabled(false);
        box.setChecked(active || manual);
        box.setText(box.getTag().toString() + (active ? " · " + hint : ""));
        box.setEnabled(!active);
    }

    static void appendArguments(Context context, List<String> arguments) {
        selectedProfile(context);
        SharedPreferences preferences = preferences(context);
        String origin = preferences.getString("expansionOrigin", "");
        if (!preferences.getBoolean(ROGUELIKE, false) && preferences.getBoolean("--zalibas-expansion", false)
                && ("copy".equals(origin) || "new".equals(origin))) {
            arguments.add("--expansion-" + origin + "-campaign");
        }
        for (String[] option : OPTIONS) {
            if (selected(preferences, option[0])) arguments.add(option[0]);
        }
    }

    private static SharedPreferences preferences(Context context) {
        return context.getSharedPreferences("mods", Context.MODE_PRIVATE);
    }
}
