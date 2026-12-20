/* SPDX-License-Identifier: MPL-2.0 */
package org.touchhle.android;

import android.app.*;
import android.content.*;
import android.net.Uri;
import android.os.Bundle;
import android.widget.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.*;
import org.json.JSONObject;

/** Native Android front end. Imports and diagnostic exports are user-selected. */
public final class LauncherActivity extends Activity {
    private static final int IMPORT=10,EXPORT=11,SAVE_IMPORT=12,SAVE_EXPORT=13,BACKUP_EXPORT=14,OLD_EXPORT=15;
    private SaveStore transfer;
    private String oldBackup;
    private SaveStore.Pending pending;
    private Button older,recover;
    private final java.util.List<android.view.View> pausedControls=new java.util.ArrayList<>();
    private final ExecutorService worker=Executors.newSingleThreadExecutor();
    private GameStore store;private TextView status;private Button start,choose,export,saveImport,saveExport,backupExport;private boolean working;
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        LinearLayout root=new LinearLayout(this);root.setOrientation(LinearLayout.VERTICAL);
        int pad=(int)(24*getResources().getDisplayMetrics().density);root.setPadding(pad,pad,pad,pad);
        TextView title=new TextView(this);title.setText("Hunter Island");title.setTextSize(28);title.setTypeface(null, android.graphics.Typeface.BOLD);root.addView(title);
        TextView subtitle=new TextView(this);subtitle.setText("Android preview · touchHLE");root.addView(subtitle);
        LinearLayout advanced = new LinearLayout(this);
        advanced.setOrientation(LinearLayout.VERTICAL);
        LinearLayout campaign = new LinearLayout(this);
        campaign.setOrientation(LinearLayout.VERTICAL);
        root.addView(campaign);
        DisplayOptions.addControls(this, root, advanced);
        Button disclosure = new Button(this); disclosure.setText("Advanced ▸"); root.addView(disclosure);
        root.addView(advanced); advanced.setVisibility(android.view.View.GONE);
        disclosure.setOnClickListener(v -> {
            boolean open = advanced.getVisibility() != android.view.View.VISIBLE;
            advanced.setVisibility(open ? android.view.View.VISIBLE : android.view.View.GONE);
            disclosure.setText(open ? "Advanced ▾" : "Advanced ▸");
        });
        LanguageOptions.addControls(this, advanced);
        ModOptions.addControls(this, campaign, advanced);
        status=new TextView(this);status.setPadding(0,pad,0,pad);root.addView(status);
        choose=new Button(this);choose.setText("Import your IPA…");root.addView(choose);
        start=new Button(this);start.setText("Play");root.addView(start);
        export=new Button(this);export.setText("Export diagnostics…");advanced.addView(export);
        saveImport=new Button(this);saveImport.setText("Import save…");advanced.addView(saveImport);
        saveExport=new Button(this);saveExport.setText("Export save…");advanced.addView(saveExport);
        backupExport=new Button(this);backupExport.setText("Export pre-import backup…");advanced.addView(backupExport);
        older=new Button(this);older.setText("Export older backup (unassigned)…");advanced.addView(older);
        recover=new Button(this);recover.setText("Recover interrupted import…");advanced.addView(recover);
        Button licenses=new Button(this);licenses.setText("Licenses and source information");advanced.addView(licenses);
        TextView privacy=new TextView(this);privacy.setPadding(0,pad,0,0);
        privacy.setText("Your game and saves stay on this device.");advanced.addView(privacy);
        ScrollView page=new ScrollView(this);page.setFillViewport(true);page.setFitsSystemWindows(true);page.addView(root);setContentView(page);
        try {store=new GameStore(this);refresh();}catch(Exception e){error(e);busy(true);}
        choose.setOnClickListener(v->{
            Intent intent=new Intent(Intent.ACTION_OPEN_DOCUMENT);intent.setType("*/*");intent.addCategory(Intent.CATEGORY_OPENABLE);
            startActivityForResult(intent,IMPORT);
        });
        start.setOnClickListener(v -> {
            Runnable launch = () -> run(() -> {
                File game = store.game();
                ui(() -> { Intent intent = new Intent(this, MainActivity.class); intent.putExtra("game",game.getAbsolutePath()); startActivity(intent); });
            });
            if (ModOptions.campaignProfile(this).endsWith("-expansion")) {
                ModOptions.chooseCampaign(this, launch, () -> {});
            } else { launch.run(); }
        });
        export.setOnClickListener(v->{
            Intent intent=new Intent(Intent.ACTION_CREATE_DOCUMENT);intent.setType("application/json");intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.putExtra(Intent.EXTRA_TITLE,"HunterIsland-Android-Diagnostics.json");startActivityForResult(intent,EXPORT);
        });
        saveImport.setOnClickListener(v->{
            if(!selectTransfer(false))return;
            new AlertDialog.Builder(this).setTitle("Import save")
                .setMessage("Destination: "+SaveStore.label(transfer.profile())+"\nChoose a save ZIP. You can review it before replacing this campaign. Test collections are never overwritten.")
                .setNegativeButton("Cancel",null).setPositiveButton("Choose ZIP…",(d,w)->{
                    Intent intent=new Intent(Intent.ACTION_OPEN_DOCUMENT);intent.setType("*/*");intent.addCategory(Intent.CATEGORY_OPENABLE);startActivityForResult(intent,SAVE_IMPORT);
                }).show();
        });
        saveExport.setOnClickListener(v->{if(selectTransfer(true))chooseSaveOutput(SAVE_EXPORT,transfer.profile()+"-save.zip");});
        backupExport.setOnClickListener(v->{
            if(!selectTransfer(false))return;
            if(transfer.latestBackup()==null){error(new IOException("No pre-import checkpoint for "+SaveStore.label(transfer.profile())+". Older backups are listed separately."));return;}
            chooseSaveOutput(BACKUP_EXPORT,transfer.profile()+"-previous.zip");
        });
        older.setOnClickListener(v->{
            if(!selectTransfer(false))return;
            File[] files=transfer.legacyCopies();
            if(files.length==0){error(new IOException("No older backups found."));return;}
            String[] names=new String[files.length];
            for(int i=0;i<names.length;i++)names[i]=files[i].getName();
            new AlertDialog.Builder(this).setTitle("Older backups · campaign unknown")
                .setItems(names,(d,i)->{oldBackup=names[i];chooseSaveOutput(OLD_EXPORT,oldBackup);})
                .setNegativeButton("Cancel",null).show();
        });
        recover.setOnClickListener(v->{
            if(!selectTransfer(false))return;
            SaveStore chosen=transfer;
            if(!chosen.ambiguousLegacy()){run(()->{
                chosen.recoverLockedUnderLock();
                ui(()->new AlertDialog.Builder(this).setTitle("Recovery checked")
                    .setMessage("No interrupted import remains for "+SaveStore.label(chosen.profile())+".")
                    .setPositiveButton("OK",null).show());
            });return;}
            new AlertDialog.Builder(this).setTitle("Assign interrupted import")
                .setMessage("Older builds shared an import journal. Continue only if the interrupted import targeted "+SaveStore.label(chosen.profile())+". If unsure, cancel. No files are changed on cancel.")
                .setPositiveButton("Confirm original destination",(d,w)->run(chosen::confirmLegacyProfile)).setNegativeButton("Cancel",null).show();
        });
        licenses.setOnClickListener(v->startActivity(new Intent(this,LicenseActivity.class)));
    }
    private boolean selectTransfer(boolean selected){
        try{transfer=new SaveStore(this,selected);return true;}
        catch(Exception e){error(e);return false;}
    }
    private void confirmImport(SaveStore.Pending staged) {
        if(isDestroyed() || isFinishing()){staged.close();return;}
        pending=staged;
        new AlertDialog.Builder(this).setTitle("Replace campaign?")
            .setMessage(staged.description()).setNegativeButton("Cancel",null)
            .setOnDismissListener(d->{if(pending==staged){staged.close();pending=null;}})
            .setPositiveButton("Import",(d,w)->{
                pending=null;
                run(()->{
                    try(SaveStore.Pending item=staged){
                        int files=item.commit();
                        String backup=item.previous?" You can export the previous checkpoint from Advanced.":" There was no prior playable checkpoint to export.";
                        ui(()->new AlertDialog.Builder(this).setTitle("Save imported").setMessage(files+" files imported."+backup).setPositiveButton("OK",null).show());
                    }
                });
            }).show();
    }
    private interface Action {void run() throws Exception;}
    private void chooseSaveOutput(int request,String filename){
        Intent intent=new Intent(Intent.ACTION_CREATE_DOCUMENT);intent.setType("application/zip");intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.putExtra(Intent.EXTRA_TITLE,filename);startActivityForResult(intent,request);
    }
    private void ui(Runnable action){runOnUiThread(()->{if(!isDestroyed() && !isFinishing())action.run();});}
    private void run(Action action) {
        if(isDestroyed() || isFinishing())return;
        busy(true);status.setText("Please wait…");
        worker.execute(()->{try{action.run();ui(this::refresh);}catch(Exception e){ui(()->{refresh();error(e);});}});
    }
    private void pauseControls(android.view.View view){
        if(view instanceof android.view.ViewGroup && !(view instanceof Spinner)){
            android.view.ViewGroup group=(android.view.ViewGroup)view;
            for(int i=0;i<group.getChildCount();i++)pauseControls(group.getChildAt(i));
        }else if(view.isEnabled() && (view instanceof Button || view instanceof Spinner)){
            view.setEnabled(false);
            pausedControls.add(view);
        }
    }
    private void busy(boolean value){
        if(working==value)return;
        working=value;
        if(value)pauseControls(findViewById(android.R.id.content));
        else{
            for(android.view.View view:pausedControls)view.setEnabled(true);
            pausedControls.clear();
        }
    }
    private void refresh() {
        if(isFinishing() || isDestroyed())return;
        busy(false);
        try {
            JSONObject data=store.settings();boolean ready=data.has("sha256");start.setEnabled(ready);
            status.setText(ready?"Hunter Island "+data.optString("version")+" is ready to play.":"Import your own decrypted Hunter Island IPA. Version 2.02 has been tested.");
        } catch(Exception e){status.setText("Could not read the imported game settings.");start.setEnabled(false);}
    }
    private void error(Exception e){if(!isFinishing())new AlertDialog.Builder(this).setTitle("Operation failed").setMessage(e.getMessage()).setPositiveButton("OK",null).show();}
    @Override protected void onActivityResult(int request,int result,Intent intent) {
        super.onActivityResult(request,result,intent);
        if(result!=RESULT_OK || intent==null || intent.getData()==null)return;
        Uri uri=intent.getData();
        if(request==IMPORT)run(()->{
            IpaInspector.Info info=store.importGame(uri);
            if(!info.version.equals("2.02"))ui(()->new AlertDialog.Builder(this).setTitle("Untested game version").setMessage("Imported: "+info.version+". Version 2.02 is the one we have tested.").setPositiveButton("OK",null).show());
        });
        if(request==EXPORT)run(()->{
            JSONObject data=new JSONObject();data.put("schema","hunter-android-diagnostics-v1");data.put("app_version",BuildConfig.VERSION_NAME);
            data.put("android_api",android.os.Build.VERSION.SDK_INT);data.put("device_model",android.os.Build.MODEL);
            data.put("language",LanguageOptions.selectedLanguage(this));
            data.put("game",store.diagnosticGame());data.put("includes_saves",false);data.put("includes_raw_logs",false);
            try(OutputStream out=getContentResolver().openOutputStream(uri,"wt")) {
                if(out==null)throw new IOException("Could not open the export destination");out.write(data.toString(2).getBytes(StandardCharsets.UTF_8));
            }
        });
        if(request==SAVE_IMPORT||request==SAVE_EXPORT||request==BACKUP_EXPORT||request==OLD_EXPORT){
            SaveStore chosen=transfer;transfer=null;
            if(chosen==null){error(new IOException("The launcher was restarted. Select the campaign and try again."));return;}
            if(request==SAVE_IMPORT){
                run(()->{
                    SaveStore.Pending item=chosen.prepare(uri);
                    runOnUiThread(()->confirmImport(item));
                });
            }else{
                String legacy=oldBackup;
                run(()->{
                    if(request==SAVE_EXPORT)chosen.exportCurrent(uri);
                    else if(request==OLD_EXPORT)chosen.exportLegacy(legacy,uri);
                    else chosen.exportLatestBackup(uri);
                    ui(()->new AlertDialog.Builder(this).setTitle("Backup exported").setMessage("The save ZIP was written to the selected location.").setPositiveButton("OK",null).show());
                });
            }
        }
    }
    @Override protected void onResume(){super.onResume();if(store!=null && !working)refresh();}
    @Override protected void onDestroy(){if(pending!=null)pending.close();worker.shutdown();super.onDestroy();}
}
