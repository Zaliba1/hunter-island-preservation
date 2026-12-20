/* SPDX-License-Identifier: MPL-2.0 */
package org.touchhle.android;

import static org.junit.Assert.*;
import android.content.Context;
import android.net.Uri;
import org.json.*;
import org.junit.*;
import org.junit.runner.RunWith;
import org.robolectric.*;
import org.robolectric.annotation.Config;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.security.MessageDigest;
import java.util.*;
import java.util.concurrent.CountDownLatch;
import java.util.zip.*;

@RunWith(RobolectricTestRunner.class)
@Config(sdk={26,35})
public class SaveTransferTest {
    private Context context;private Path root;
    @Before public void setup(){context=RuntimeEnvironment.getApplication();root=context.getExternalFilesDir(null).toPath().resolve("touchHLE_sandbox").resolve(IpaInspector.BUNDLE);}
    private static String hash(byte[] bytes)throws Exception{StringBuilder s=new StringBuilder();for(byte b:MessageDigest.getInstance("SHA-256").digest(bytes))s.append(String.format(Locale.ROOT,"%02x",b&255));return s.toString();}
    private static byte[] pack(Map<String,byte[]> files,String bundle,boolean corrupt)throws Exception {
        JSONObject records=new JSONObject();for(Map.Entry<String,byte[]> e:files.entrySet())records.put(e.getKey(),new JSONObject().put("bytes",e.getValue().length).put("sha256",corrupt?"0".repeat(64):hash(e.getValue())));
        JSONObject m=new JSONObject().put("schema",SaveStore.SCHEMA).put("bundle",bundle).put("emulator_savestate",false).put("files",records);
        ByteArrayOutputStream bytes=new ByteArrayOutputStream();try(ZipOutputStream z=new ZipOutputStream(bytes)){
            z.putNextEntry(new ZipEntry("manifest.json"));z.write(m.toString().getBytes(StandardCharsets.UTF_8));z.closeEntry();
            for(Map.Entry<String,byte[]> e:files.entrySet()){z.putNextEntry(new ZipEntry(e.getKey()));z.write(e.getValue());z.closeEntry();}
        }return bytes.toByteArray();
    }
    private Uri register(byte[] bytes){Uri u=Uri.parse("content://private-test/save-"+UUID.randomUUID()+".zip");Shadows.shadowOf(context.getContentResolver()).registerInputStream(u,new ByteArrayInputStream(bytes));return u;}
    private Path original()throws Exception{Path p=root.resolve("Documents/saves0/sv_1");Files.createDirectories(p.getParent());Files.write(p,"phone-original".getBytes(StandardCharsets.UTF_8));return p;}
    private byte[] exported(SaveStore store,boolean previous)throws Exception {
        ByteArrayOutputStream bytes=new ByteArrayOutputStream();Uri u=Uri.parse("content://private-test/export-"+UUID.randomUUID()+".zip");
        Shadows.shadowOf(context.getContentResolver()).registerOutputStream(u,bytes);
        if(previous)store.exportLatestBackup(u);else store.exportCurrent(u);return bytes.toByteArray();
    }
    private Map<String,byte[]> contents(byte[] bytes)throws Exception {
        Map<String,byte[]> data=new HashMap<>();try(ZipInputStream z=new ZipInputStream(new ByteArrayInputStream(bytes))){ZipEntry e;while((e=z.getNextEntry())!=null){ByteArrayOutputStream b=new ByteArrayOutputStream();byte[] buf=new byte[1024];int n;while((n=z.read(buf))!=-1)b.write(buf,0,n);data.put(e.getName(),b.toByteArray());}}return data;
    }
    @Test public void pcImportPreservesPreviousAndExportsPortableCheckpoint()throws Exception {
        original();SaveStore store=checked("pc-checkpoint".getBytes(StandardCharsets.UTF_8));Map<String,byte[]> pc=new LinkedHashMap<>();pc.put("guest-data/Documents/saves0/sv_2","pc-checkpoint".getBytes(StandardCharsets.UTF_8));pc.put("diagnostics/note.txt","ignored".getBytes(StandardCharsets.UTF_8));
        assertEquals(1,store.importSave(register(pack(pc,IpaInspector.BUNDLE,false))));assertFalse(Files.exists(root.resolve("Documents/saves0/sv_1")));
        assertEquals("pc-checkpoint",new String(Files.readAllBytes(root.resolve("Documents/saves0/sv_2")),StandardCharsets.UTF_8));
        Map<String,byte[]> before=contents(exported(store,true));assertEquals("phone-original",new String(before.get("guest-data/Documents/saves0/sv_1"),StandardCharsets.UTF_8));
        String backup=store.latestBackup().getName();Map<String,byte[]> after=contents(exported(store,false));assertTrue(after.containsKey("guest-data/Documents/saves0/sv_2"));assertEquals(backup,store.latestBackup().getName());
        JSONObject m=new JSONObject(new String(after.get("manifest.json"),StandardCharsets.UTF_8));assertEquals(SaveStore.SCHEMA,m.getString("schema"));assertFalse(m.getBoolean("emulator_savestate"));assertFalse(m.toString().contains("content://"));assertEquals(1,m.getJSONObject("files").length());
    }
    @Test public void selectedTestExportDoesNotReadOrModifyNormalProfile()throws Exception {
        Path normal=original();Path test=root.resolveSibling("pockettrend.hunterisland-test-v1").resolve("Documents/saves0/sv_8");
        Files.createDirectories(test.getParent());Files.write(test,"test-checkpoint".getBytes(StandardCharsets.UTF_8));
        context.getSharedPreferences("mods",Context.MODE_PRIVATE).edit().putBoolean("--hunter-test-save",true).commit();
        Map<String,byte[]> selected=contents(exported(new SaveStore(context,true),false));
        assertEquals("test-checkpoint",new String(selected.get("guest-data/Documents/saves0/sv_8"),StandardCharsets.UTF_8));
        assertFalse(selected.containsKey("guest-data/Documents/saves0/sv_1"));
        assertEquals("phone-original",new String(Files.readAllBytes(normal),StandardCharsets.UTF_8));
        assertTrue(contents(exported(new SaveStore(context),false)).containsKey("guest-data/Documents/saves0/sv_1"));
    }
    @Test public void testingRequiresASeedAndCanResumeWithoutNormalSave()throws Exception {
        context.getSharedPreferences("mods",Context.MODE_PRIVATE).edit().putBoolean("--hunter-test-save",true).commit();
        try{ModOptions.requireTestingSeed(context);fail("Missing seed accepted");}catch(IOException expected){}
        Path p=original();ModOptions.requireTestingSeed(context);Files.delete(p);
        Path marker=root.resolveSibling("pockettrend.hunterisland-test-v1").resolve("test-profile.json");
        Files.createDirectories(marker.getParent());Files.write(marker,"{}".getBytes(StandardCharsets.UTF_8));
        ModOptions.requireTestingSeed(context); // Full marker validation belongs to the shared core.
    }
    @Test public void levelOneExportIsSeparateFromBothOtherCollections()throws Exception {
        Path normal=original();
        Path full=root.resolveSibling("pockettrend.hunterisland-test-v1").resolve("Documents/saves0/sv_2");
        Path level1=root.resolveSibling("pockettrend.hunterisland-level1-v1").resolve("Documents/saves0/sv_3");
        for(Path p:Arrays.asList(full,level1)){Files.createDirectories(p.getParent());Files.write(p,p.equals(full)?new byte[]{50}:new byte[]{1});}
        context.getSharedPreferences("mods",Context.MODE_PRIVATE).edit().putBoolean("--hunter-level1-save",true).commit();
        Map<String,byte[]> data=contents(exported(new SaveStore(context,true),false));
        assertArrayEquals(new byte[]{1},data.get("guest-data/Documents/saves0/sv_3"));
        assertFalse(data.containsKey("guest-data/Documents/saves0/sv_2"));
        assertFalse(data.containsKey("guest-data/Documents/saves0/sv_1"));
        assertArrayEquals(new byte[]{50},Files.readAllBytes(full));
        assertEquals("phone-original",new String(Files.readAllBytes(normal),StandardCharsets.UTF_8));
    }
    @Test public void triple99ExportReadsOnlyItsOwnFourthProfile()throws Exception {
        Path normal=original();
        Path full=root.resolveSibling("pockettrend.hunterisland-test-v1").resolve("Documents/saves0/sv_2");
        Path level1=root.resolveSibling("pockettrend.hunterisland-level1-v1").resolve("Documents/saves0/sv_3");
        Path triple=root.resolveSibling("pockettrend.hunterisland-triple99-v1").resolve("Documents/saves0/sv_4");
        for(Path path:Arrays.asList(full,level1,triple)){
            Files.createDirectories(path.getParent());Files.write(path,path.equals(triple)?new byte[]{99}:new byte[]{1});
        }
        context.getSharedPreferences("mods",Context.MODE_PRIVATE).edit().putBoolean("--hunter-triple99-save",true).commit();
        Map<String,byte[]> data=contents(exported(new SaveStore(context,true),false));
        assertArrayEquals(new byte[]{99},data.get("guest-data/Documents/saves0/sv_4"));
        assertFalse(data.containsKey("guest-data/Documents/saves0/sv_3"));
        assertFalse(data.containsKey("guest-data/Documents/saves0/sv_2"));
        assertFalse(data.containsKey("guest-data/Documents/saves0/sv_1"));
        assertArrayEquals(new byte[]{1},Files.readAllBytes(full));
        assertArrayEquals(new byte[]{1},Files.readAllBytes(level1));
        assertEquals("phone-original",new String(Files.readAllBytes(normal),StandardCharsets.UTF_8));
    }
    @Test public void invalidHashAndWrongBundleKeepCurrentCheckpoint()throws Exception {
        Path p=original();SaveStore store=new SaveStore(context);Map<String,byte[]> pc=Collections.singletonMap("guest-data/Documents/saves0/sv_2",new byte[]{1});
        for(byte[] bad:new byte[][]{pack(pc,IpaInspector.BUNDLE,true),pack(pc,"other.game",false),pack(Collections.singletonMap("diagnostics/note.txt",new byte[]{1}),IpaInspector.BUNDLE,false)}){
            try{store.importSave(register(bad));fail("Invalid package accepted");}catch(Exception expected){}
            assertEquals("phone-original",new String(Files.readAllBytes(p),StandardCharsets.UTF_8));assertNull(store.latestBackup());
        }
    }
    @Test public void traversalCaseDuplicatesAndGameCopiesAreRejected()throws Exception {
        Path p=original();SaveStore store=new SaveStore(context);
        for(Map<String,byte[]> bad:Arrays.asList(Collections.singletonMap("guest-data/../../outside",new byte[]{1}),Collections.singletonMap("guest-data/game.ipa",new byte[]{1}),new LinkedHashMap<String,byte[]>(){{put("guest-data/Documents/X",new byte[]{1});put("guest-data/documents/x",new byte[]{2});}})){
            try{store.importSave(register(pack(bad,IpaInspector.BUNDLE,false)));fail("Unsafe package accepted");}catch(Exception expected){}
            assertEquals("phone-original",new String(Files.readAllBytes(p),StandardCharsets.UTF_8));
        }
    }
    @Test public void truncatedArchiveDoesNotReplaceCurrentCheckpoint()throws Exception {
        Path p=original();byte[] valid=pack(Collections.singletonMap("guest-data/Documents/data",new byte[1024]),IpaInspector.BUNDLE,false);
        try{new SaveStore(context).importSave(register(Arrays.copyOf(valid,valid.length/2)));fail("Truncated archive accepted");}catch(Exception expected){}
        assertEquals("phone-original",new String(Files.readAllBytes(p),StandardCharsets.UTF_8));
    }
    @Test public void interruptedRenameIsRecoveredBeforeGameLaunch()throws Exception {
        original();GameStore game=new GameStore(context);game.importGame(register(PreservationFrameworkTest.fixture(IpaInspector.BUNDLE)));
        Path old=root.resolveSibling(".hunter-old-"+UUID.randomUUID()),stage=root.resolveSibling(".hunter-stage-"+UUID.randomUUID());SaveStore.moveDirectory(root,old);Files.createDirectories(stage);Files.write(stage.resolve("new-data"),new byte[]{2});
        JSONObject j=new JSONObject().put("old",old.getFileName().toString()).put("stage",stage.getFileName().toString()).put("had_original",true);
        Files.write(context.getFilesDir().toPath().resolve("save-import-journal.json"),j.toString().getBytes(StandardCharsets.UTF_8));
        assertTrue(game.game().isFile());assertEquals("phone-original",new String(Files.readAllBytes(root.resolve("Documents/saves0/sv_1")),StandardCharsets.UTF_8));assertFalse(Files.exists(stage));
    }
    @Test public void interruptedFirstImportRollsBackToEmptyData()throws Exception {
        Path old=root.resolveSibling(".hunter-old-"+UUID.randomUUID()),stage=root.resolveSibling(".hunter-stage-"+UUID.randomUUID());Files.createDirectories(stage);Files.write(stage.resolve("new-data"),new byte[]{2});
        JSONObject j=new JSONObject().put("old",old.getFileName().toString()).put("stage",stage.getFileName().toString()).put("had_original",false);
        Files.write(context.getFilesDir().toPath().resolve("save-import-journal.json"),j.toString().getBytes(StandardCharsets.UTF_8));
        new SaveStore(context).recoverLocked();assertTrue(Files.isDirectory(root));assertFalse(Files.exists(stage));
    }
    @Test public void runningNativeThreadBlocksSaveMutation()throws Exception {
        Path p=original();java.lang.reflect.Field field=org.libsdl.app.SDLActivity.class.getDeclaredField("mSDLThread");field.setAccessible(true);CountDownLatch ready=new CountDownLatch(1);
        Thread thread=new Thread(()->{ready.countDown();try{Thread.sleep(30000);}catch(InterruptedException ignored){}});thread.start();ready.await();field.set(null,thread);
        try {
            SaveStore store=new SaveStore(context);try{store.importSave(register(new byte[]{0}));fail("Active game import accepted");}catch(IOException expected){}
            try{exported(store,false);fail("Active game export accepted");}catch(IOException expected){}
            assertEquals("phone-original",new String(Files.readAllBytes(p),StandardCharsets.UTF_8));
        }finally{field.set(null,null);thread.interrupt();thread.join();}
    }
    private void select(boolean expansion,boolean rogue){
        context.getSharedPreferences("mods",Context.MODE_PRIVATE).edit().clear()
            .putBoolean("--zalibas-expansion",expansion).putBoolean("--hunter-roguelike",rogue).commit();
    }
    private static android.widget.Button button(android.view.View view, String text) {
        if(view instanceof android.widget.Button && text.contentEquals(((android.widget.Button)view).getText()))
            return (android.widget.Button)view;
        if(view instanceof android.view.ViewGroup) {
            android.view.ViewGroup group=(android.view.ViewGroup)view;
            for(int i=0;i<group.getChildCount();i++){
                android.widget.Button found=button(group.getChildAt(i),text);
                if(found!=null)return found;
            }
        }
        return null;
    }
    private static android.app.AlertDialog dialog() {
        android.app.AlertDialog dialog=org.robolectric.shadows.ShadowAlertDialog.getLatestAlertDialog();
        assertNotNull(dialog);
        assertTrue(dialog.isShowing());
        return dialog;
    }
    private static String message() {
        android.widget.TextView label=dialog().findViewById(android.R.id.message);
        return label.getText().toString();
    }
    private static void waitForWorker(LauncherActivity activity)throws Exception{
        // Wait for this Activity's own queue so the assertions never race I/O.
        java.lang.reflect.Field field=LauncherActivity.class.getDeclaredField("worker");
        field.setAccessible(true);
        ((java.util.concurrent.ExecutorService)field.get(activity)).submit(()->{})
            .get(30,java.util.concurrent.TimeUnit.SECONDS);
        Shadows.shadowOf(android.os.Looper.getMainLooper()).idle();
    }
    private void importFromPicker(LauncherActivity activity,Uri source,boolean changeCampaign)throws Exception{
        android.view.View parent=activity.getWindow().getDecorView();
        android.widget.Button more=button(parent,"Advanced ▸");
        if(more!=null)more.performClick();
        android.widget.Button importer=button(parent,"Import save…");
        assertTrue(importer.isEnabled());
        importer.performClick();
        assertTrue(message().contains("Destination: Campaign · Original"));
        dialog().getButton(android.content.DialogInterface.BUTTON_POSITIVE).performClick();
        Shadows.shadowOf(android.os.Looper.getMainLooper()).idle();
        org.robolectric.shadows.ShadowActivity.IntentForResult request=
            Shadows.shadowOf(activity).getNextStartedActivityForResult();
        assertEquals(android.content.Intent.ACTION_OPEN_DOCUMENT,request.intent.getAction());
        if(changeCampaign)select(true,false);
        activity.onActivityResult(request.requestCode,android.app.Activity.RESULT_OK,
            new android.content.Intent().setData(source));
        assertFalse(importer.isEnabled());
        waitForWorker(activity);
        assertTrue(importer.isEnabled());
        assertFalse(button(parent,"Play").isEnabled());
    }
    private long pendingImports()throws Exception{
        try(DirectoryStream<Path> items=Files.newDirectoryStream(context.getCacheDir().toPath(),"save-import-*.zip")){
            long count=0;
            for(Path ignored:items)count++;
            return count;
        }
    }
    @Test public void copiedCheckpointInLauncherCanBeCancelledAndRecreated()throws Exception{
        String fixture=System.getenv("HI_SAVE_TEST_ROOT");
        Assume.assumeNotNull(fixture);
        byte[] source=Files.readAllBytes(Paths.get(fixture).resolveSibling("portable")
            .resolve(IpaInspector.BUNDLE+"-expansion.report.zip"));
        Path slot=original();
        byte[] before=Files.readAllBytes(slot);
        select(false,false);
        try(org.robolectric.android.controller.ActivityController<LauncherActivity> controller=
                Robolectric.buildActivity(LauncherActivity.class).setup()){
            for(boolean recreate:new boolean[]{false,true}){
                importFromPicker(controller.get(),register(source),false);
                assertTrue(message().contains("Source: Campaign · Expansion"));
                assertTrue(message().contains("Slots: 0"));
                assertTrue(message().contains("Destination: Campaign · Original"));
                assertEquals(1,pendingImports());
                if(recreate)controller.recreate();
                else dialog().getButton(android.content.DialogInterface.BUTTON_NEGATIVE).performClick();
                Shadows.shadowOf(android.os.Looper.getMainLooper()).idle();
                assertEquals(0,pendingImports());
                assertArrayEquals(before,Files.readAllBytes(slot));
                assertNull(new SaveStore(context).latestBackup());
            }
        }
    }
    @Test public void changedCampaignDuringPickerNeverTransfersFiles()throws Exception{
        Path slot=original();
        byte[] before=Files.readAllBytes(slot);
        select(false,false);
        try(org.robolectric.android.controller.ActivityController<LauncherActivity> controller=
                Robolectric.buildActivity(LauncherActivity.class).setup()){
            importFromPicker(controller.get(),register(pack(Collections.singletonMap(
                "guest-data/Documents/saves0/sv_1",before),IpaInspector.BUNDLE,false)),true);
            assertTrue(message().contains("selected campaign changed"));
            assertEquals(0,pendingImports());
            assertArrayEquals(before,Files.readAllBytes(slot));
            assertFalse(Files.exists(root.resolveSibling(IpaInspector.BUNDLE+"-expansion")));
        }
    }
    private SaveStore checked(byte[] expected)throws Exception{
        return new SaveStore(context,false,(game,stage)->{
            Path p=stage.resolve("Documents/saves0/sv_2");
            if(!Files.isRegularFile(p)||!Arrays.equals(Files.readAllBytes(p),expected))throw new IOException("unreadable");
        });
    }
    private void reject(SaveStore store,Map<String,byte[]> file)throws Exception{
        try{store.importSave(register(pack(file,IpaInspector.BUNDLE,false)));fail("invalid save accepted");}
        catch(IOException expected){}
    }
    @Test public void proofOfCheckpointRequiredBeforeAnyRename()throws Exception{
        byte[] valid="valid-checkpoint".getBytes(StandardCharsets.UTF_8);
        SaveStore store=checked(valid);
        Path start=original();byte[] before=Files.readAllBytes(start);
        for(String invalid:new String[]{".campaign-origin-v1","Documents/slots/sv_2","Documents/saves0/sv_2.tmp",
             "Documents/savesx/sv_3","Library/Preferences/example.plist","Documents/saves0/sv_2"}){
            reject(store,Collections.singletonMap("guest-data/"+invalid,new byte[]{9}));
            assertArrayEquals(before,Files.readAllBytes(start));assertNull(store.latestBackup());
        }
        reject(store,Collections.singletonMap("guest-data/Documents/saves0/sv_2",new byte[0]));
        assertArrayEquals(before,Files.readAllBytes(start));
        assertNull(store.latestBackup());
    }
    @Test public void realCopiesRetainTheirOwnBackupAndManifest()throws Exception{
        String fixtures=System.getenv("HI_SAVE_TEST_ROOT");
        Assume.assumeNotNull(fixtures);
        List<SaveStore> stores=new ArrayList<>();List<byte[]> expected=new ArrayList<>();
        int index=0;
        for(boolean rogue:new boolean[]{false,true})for(boolean expansion:new boolean[]{false,true}){
            select(expansion,rogue);
            Path folder=Paths.get(fixtures,new String[]{"normal","expansion","rogue","both"}[index++],"Documents","saves0");
            Path[] copies;
            try(java.util.stream.Stream<Path> files=Files.list(folder)){
                copies=files.filter(p->p.getFileName().toString().matches("sv_[0-9]+")).sorted().toArray(Path[]::new);
            }
            assertTrue(copies.length>1);
            byte[] original=Files.readAllBytes(copies[0]),replacement=Files.readAllBytes(copies[copies.length-1]);
            SaveStore store=checked(replacement);stores.add(store);expected.add(original);
            Path target=root.resolveSibling(store.profile()).resolve("Documents/saves0/sv_1");
            Files.createDirectories(target.getParent());Files.write(target,original);
            Map<String,byte[]> archive=new LinkedHashMap<>();
            archive.put("guest-data/Documents/saves0/sv_2",replacement);
            archive.put("guest-data/Documents/saves3/sv_22",original);
            try(SaveStore.Pending pending=store.prepare(register(pack(archive,IpaInspector.BUNDLE,false)))){
                assertEquals(2,pending.summary.slots.size());assertEquals(2,pending.commit());assertTrue(pending.previous);
            }
            assertArrayEquals(replacement,Files.readAllBytes(target.resolveSibling("sv_2")));
            Map<String,byte[]> fresh=contents(exported(store,false));
            assertEquals(store.profile(),new JSONObject(new String(fresh.get("manifest.json"),StandardCharsets.UTF_8)).getString("profile"));
            assertArrayEquals(replacement,fresh.get("guest-data/Documents/saves0/sv_2"));
        }
        index=0;
        for(boolean rogue:new boolean[]{false,true})for(boolean expansion:new boolean[]{false,true}){
            select(expansion,rogue);SaveStore store=stores.get(index);
            Map<String,byte[]> prev=contents(exported(store,true));
            assertArrayEquals(expected.get(index++),prev.get("guest-data/Documents/saves0/sv_1"));
            assertEquals(store.profile(),new JSONObject(new String(prev.get("manifest.json"),StandardCharsets.UTF_8)).getString("profile"));
        }
    }
    @Test public void selectionChangeCancelsPreparedImport()throws Exception{
        Path first=original();byte[] before=Files.readAllBytes(first);byte[] data=new byte[]{4};
        try(SaveStore.Pending item=checked(data).prepare(register(pack(Collections.singletonMap("guest-data/Documents/saves0/sv_2",data),IpaInspector.BUNDLE,false)))){
            select(true,true);
            try{item.commit();fail("selection change was ignored");}catch(IOException expected){}
            assertArrayEquals(before,Files.readAllBytes(first));assertFalse(Files.exists(root.resolveSibling(ModOptions.campaignProfile(context))));
        }
    }
    @Test public void legacyJournalNeedsExplicitDecision()throws Exception{
        select(false,true);SaveStore a=new SaveStore(context);
        Path old=root.resolveSibling(".hunter-old-"+UUID.randomUUID()),stage=root.resolveSibling(".hunter-stage-"+UUID.randomUUID());
        Files.createDirectories(old);Files.createDirectories(stage);Files.write(old.resolve("tag"),new byte[]{7});
        Path legacy=context.getFilesDir().toPath().resolve("save-import-journal-expansion.json");
        JSONObject state=new JSONObject().put("old",old.getFileName().toString()).put("stage",stage.getFileName().toString()).put("had_original",true);
        Files.write(legacy,state.toString().getBytes(StandardCharsets.UTF_8));
        select(true,false);
        try{new SaveStore(context).recoverLocked();fail("ambiguous legacy journal applied");}catch(IOException expected){}
        assertTrue(Files.exists(legacy));assertTrue(Files.exists(old));
        select(false,true);a.confirmLegacyProfile();a.recoverLocked();
        assertArrayEquals(new byte[]{7},Files.readAllBytes(root.resolveSibling(a.profile()).resolve("tag")));assertFalse(Files.exists(legacy));
    }
    @Test public void emptyPreviousProfileDoesNotCreateFakeBackup()throws Exception{
        byte[] replacement=new byte[]{33};
        SaveStore store=checked(replacement);
        Files.createDirectories(root);Files.write(root.resolve(".campaign-origin-v1"),new byte[]{1,2,3});
        store.importSave(register(pack(Collections.singletonMap("guest-data/Documents/saves0/sv_2",replacement),IpaInspector.BUNDLE,false)));
        assertNull(store.latestBackup());
        assertTrue(Files.isRegularFile(root.resolve("Documents/saves0/sv_2")));
    }
    @Test public void renameRequiresAnEmptyDestinationPathInTheSameParent()throws Exception{
        Path p=original(),other=root.resolveSibling(".hunter-old-"+UUID.randomUUID());
        Files.createDirectory(other);
        for(Path target:new Path[]{other,root.getParent().resolveSibling("new-target")}){
            try{SaveStore.moveDirectory(root,target);fail("Unexpected profile replacement");}
            catch(IOException expected){}
            assertTrue(Files.isRegularFile(p));
            assertTrue(Files.isDirectory(other));
        }
    }
    // Optional host integration test. The host library exposes exactly the
    // JNI entry point used on Android, compiled with the host JDK's headers.
    @Test public void nativeImportFromBackingCopiesAndRollback()throws Exception{
        String dll=System.getenv("HI_QA_HOST_JNI_DIR"),ipa=System.getenv("HI_QA_ORIGINAL_IPA");
        String fixtures=System.getenv("HI_SAVE_TEST_ROOT");
        Assume.assumeNotNull(dll,ipa,fixtures);
        System.load(Paths.get(dll,"check"+android.os.Build.VERSION.SDK_INT+".dll").toAbsolutePath().toString());
        byte[] source=ipa.getBytes(StandardCharsets.UTF_8);
        assertFalse(NativeSaveCheck.verify(source,null));
        assertFalse(NativeSaveCheck.verify(source,new byte[0]));
        assertFalse(NativeSaveCheck.verify(source,new byte[4097]));
        int transferred=0;
        try(DirectoryStream<Path> inputs=Files.newDirectoryStream(Paths.get(fixtures).resolveSibling("portable"),"*.zip")){
            for(Path path:inputs){
                String name=path.getFileName().toString();
                select(name.contains("-expansion"),name.contains("-roguelike-"));
                SaveStore store=new SaveStore(context,false,(game,stage)->{
                    if(!NativeSaveCheck.verify(source,stage.toAbsolutePath().toString().getBytes(StandardCharsets.UTF_8)))
                        throw new IOException("unreadable");
                });
                Path destination=root.resolveSibling(store.profile());
                try(SaveStore.Pending staged=store.prepare(register(Files.readAllBytes(path)))){
                    assertTrue(name.startsWith(staged.summary.profile+"."));
                    assertTrue(staged.description().contains(SaveStore.label(store.profile())));
                    assertEquals(staged.summary.guestFiles,staged.commit());
                    assertTrue(NativeSaveCheck.verify(source,destination.toAbsolutePath().toString().getBytes(StandardCharsets.UTF_8)));
                    Map<String,byte[]> result=contents(exported(store,false));
                    for(Map.Entry<String,String> file:staged.summary.digests.entrySet())
                        assertEquals(file.getValue(),hash(result.get(file.getKey())));
                    Path original=destination.resolve("profile-tag");
                    byte[] before=Files.readAllBytes(original);
                    File backup=store.latestBackup();
                    reject(store,Collections.singletonMap("guest-data/Documents/saves0/sv_8",new byte[4096]));
                    assertArrayEquals(before,Files.readAllBytes(original));
                    assertEquals(backup,store.latestBackup());
                    transferred++;
                }
            }
        }
        assertEquals(20,transferred);
    }
    @Test public void desktopBackupsAndReportsUseTheSameReader()throws Exception{
        String base=System.getenv("HI_SAVE_TEST_ROOT");
        Assume.assumeTrue(base!=null);
        Path exports=Paths.get(base).resolveSibling("portable");
        Assume.assumeTrue(Files.isDirectory(exports));
        int n=0;
        try(DirectoryStream<Path> inputs=Files.newDirectoryStream(exports,"*.zip")){
            for(Path path:inputs){
                Path stage=context.getCacheDir().toPath().resolve("transfer-"+UUID.randomUUID());
                SaveArchive.Summary read=SaveArchive.read(path,stage,true);
                assertTrue(path.getFileName().toString().startsWith(read.profile+"."));
                assertEquals(read.profile,new String(Files.readAllBytes(stage.resolve("profile-tag")),StandardCharsets.UTF_8));
                assertFalse(read.slots.isEmpty());assertFalse(Files.exists(stage.resolve("diagnostics")));
                assertTrue(SaveArchive.files(stage).keySet().equals(read.digests.keySet()));
                n++;
            }
        }
        assertEquals(20,n);
    }
    @Test public void readerAndWriterAgreeAtCheckpointAndManifestLimits()throws Exception{
        String path="guest-data/Documents/saves4/sv_7";
        SaveArchive.Summary valid=new SaveArchive.Summary();
        valid.add(path,SaveArchive.MAX_CHECKPOINT,"abc",true);
        assertEquals(Collections.singleton("4"),valid.slots);
        for(long n:new long[]{0L,SaveArchive.MAX_CHECKPOINT+1}){
            SaveArchive.Summary invalid=new SaveArchive.Summary();
            invalid.add(path,n,"abc",false);
            assertTrue(invalid.incomplete);
            try{invalid.add(path,n,"abc",true);fail("invalid checkpoint size");}catch(IOException expected){}
        }
        SaveArchive.Summary huge=new SaveArchive.Summary();
        try{huge.add("guest-data/Documents/saves4/sv_18446744073709551616",1,"abc",true);fail("invalid index");}
        catch(IOException expected){}
        Path over=Files.createTempFile(context.getCacheDir().toPath(),"too-large",".zip");
        try(ZipOutputStream zip=new ZipOutputStream(Files.newOutputStream(over))){
            zip.putNextEntry(new ZipEntry("manifest.json"));zip.write(new byte[SaveArchive.MAX_MANIFEST+1]);zip.closeEntry();
        }
        try{SaveArchive.read(over,null,true);fail("oversized manifest");}catch(IOException expected){}
        Path checkpoint=original();
        Path empty=checkpoint.resolveSibling("sv_2");
        Files.write(empty,new byte[0]);
        assertTrue(SaveArchive.write(root,IpaInspector.BUNDLE,over,false).incomplete);
        try{SaveArchive.read(over,null,true);fail("incomplete profile accepted");}catch(IOException expected){}
        try{SaveArchive.write(root,IpaInspector.BUNDLE,over,true);fail("invalid export");}catch(IOException expected){}
    }

    @Test public void portablePathAndCheckpointLimitsAreIndependent()throws Exception{
        String path="guest-data/"+String.join("",Collections.nCopies(85,"森"));
        assertEquals(path,SaveArchive.name(path));
        try{SaveArchive.name(path+"森");fail("over 255 bytes");}catch(IOException expected){}
        String max="18446744073709551615", overflow="18446744073709551616";
        for(boolean slot:new boolean[]{false,true}){
            for(String value:new String[]{max,overflow,"0".repeat(50)+"1"}){
                String key="guest-data/Documents/saves"+(slot?value:"4")+"/sv_"+(slot?"1":value);
                SaveArchive.Summary files=new SaveArchive.Summary();
                files.add(key,1,"abc",false);
                assertEquals(value.equals(overflow),files.incomplete);
                assertEquals(value.equals(overflow),files.slots.isEmpty());
            }
        }
    }

    @Test public void badManifestOrCheckpointCrcDoesNotReplaceAnyFiles()throws Exception{
        Path keep=original();byte[] before=Files.readAllBytes(keep), payload={3,4,5};
        SaveStore store=checked(payload);
        for(int i=0;i<2;i++){
            byte[] zip=pack(Collections.singletonMap("guest-data/Documents/saves0/sv_2",payload),IpaInspector.BUNDLE,false);
            java.nio.ByteBuffer headers=java.nio.ByteBuffer.wrap(zip).order(java.nio.ByteOrder.LITTLE_ENDIAN);
            int central=headers.getInt(zip.length-6);
            if(i==1)central+=46+headers.getShort(central+28)+headers.getShort(central+30)+headers.getShort(central+32);
            assertEquals(0x02014b50,headers.getInt(central));
            zip[central+16]^=1;
            try{store.importSave(register(zip));fail("CRC mismatch");}catch(IOException expected){}
            assertArrayEquals(before,Files.readAllBytes(keep));
            assertNull(store.latestBackup());
        }
    }

    @Test public void preImportOrderSurvivesClockCorrectionAndRotation()throws Exception{
        original();
        byte[] source={12,13,14};
        String member="guest-data/Documents/saves0/sv_2";
        byte[] zip=pack(Collections.singletonMap(member,source),IpaInspector.BUNDLE,false);
        SaveStore store=checked(source);
        assertEquals(1,store.importSave(register(zip)));
        // Simulate an existing archive from a fast clock, crossing a decimal digit boundary.
        Path first=store.latestBackup().toPath();
        Path future=first.resolveSibling("HunterIsland-before-import-9999999999999-"+UUID.randomUUID()+".zip");
        Files.move(first,future);
        Path active=root.resolve("Documents/saves0/sv_2");
        for(int i=1;i<=21;i++){
            byte[] previous={(byte)i,42};
            Files.write(active,previous);
            assertEquals(1,store.importSave(register(zip)));
            assertArrayEquals(previous,contents(exported(store,true)).get(member));
            assertArrayEquals(source,Files.readAllBytes(active));
        }
        assertFalse(Files.exists(future));
        try(java.util.stream.Stream<Path> files=Files.list(first.getParent())){
            assertEquals(20,files.count());
        }
    }

    @Test public void cancellationAndPrivateRetentionStayWithinOneCampaign()throws Exception{
        Path p=original();
        byte[] source={12,13,14};
        SaveStore store=checked(source);
        byte[] zip=pack(Collections.singletonMap("guest-data/Documents/saves0/sv_2",source),IpaInspector.BUNDLE,false);
        SaveStore.Pending item=store.prepare(register(zip));
        assertTrue(item.description().contains("profile unknown"));
        assertTrue(item.description().contains("Campaign · Original"));
        item.close();
        try{item.commit();fail("cancelled import");}catch(IOException expected){}
        assertNull(store.latestBackup());assertTrue(Files.isRegularFile(p));
        Path dir=context.getFilesDir().toPath().resolve("profile-backups").resolve(store.profile());
        Path manual=dir.resolve("HunterIsland-before-import-1.zip");
        Files.createDirectories(dir);Files.write(manual,new byte[]{8});
        assertNull(store.latestBackup());
        Path neighbour=dir.resolveSibling(IpaInspector.BUNDLE+"-expansion").resolve("HunterIsland-before-import-1.zip");
        Files.createDirectories(neighbour.getParent());Files.write(neighbour,new byte[]{9});
        for(int i=0;i<23;i++){
            Path active=root.resolve("Documents/saves0/sv_2");
            if(i!=0)Files.write(active,new byte[]{(byte)i,42});
            assertEquals(1,store.importSave(register(zip)));
            assertArrayEquals(source,Files.readAllBytes(active));
        }
        try(java.util.stream.Stream<Path> files=Files.list(dir)){assertEquals(21,files.count());}
        assertArrayEquals(new byte[]{8},Files.readAllBytes(manual));
        assertArrayEquals(new byte[]{9},Files.readAllBytes(neighbour));
        assertArrayEquals(new byte[]{22,42},contents(exported(store,true)).get("guest-data/Documents/saves0/sv_2"));
        try(java.util.stream.Stream<Path> files=Files.list(root.getParent())){
            assertFalse(files.anyMatch(f->f.getFileName().toString().startsWith(".hunter-")));
        }
    }

    @Test public void publishedImportReclaimsOnlyTheExactBackedUpOldFolder()throws Exception{
        SaveStore store=new SaveStore(context);
        Path installed=original();
        for(boolean changed:new boolean[]{false,true}){
            Path old=root.resolveSibling(".hunter-old-"+UUID.randomUUID());
            Path oldSlot=old.resolve("Documents/saves0/sv_3");
            Files.createDirectories(oldSlot.getParent());Files.write(oldSlot,new byte[]{3});
            Path internal=context.getFilesDir().toPath();
            Path backup=internal.resolve("profile-backups").resolve(store.profile())
                .resolve("HunterIsland-before-import-100-"+UUID.randomUUID()+".zip");
            Files.createDirectories(backup.getParent());
            SaveArchive.write(old,store.profile(),backup,true);
            if(changed)Files.write(oldSlot,new byte[]{9});
            JSONObject state=new JSONObject().put("profile",store.profile()).put("had_original",true)
                .put("stage",".hunter-stage-"+UUID.randomUUID()).put("old",old.getFileName().toString())
                .put("backup",backup.getFileName().toString());
            Path journal=internal.resolve("save-import-journal-"+store.profile()+".json");
            Files.write(journal,state.toString().getBytes(StandardCharsets.UTF_8));
            store.recoverLocked();store.recoverLocked();
            assertEquals(changed,Files.exists(oldSlot));assertTrue(Files.isRegularFile(installed));
            assertTrue(Files.exists(backup));assertFalse(Files.exists(journal));
        }
    }

    @Test public void recoveryAll84Cases()throws Exception{
        int cases=0;
        for(int from=0;from<4;from++)for(int next=0;next<4;next++)
        for(int other=0;other<(from==next?1:2);other++)for(int step=0;step<3;step++){
            select((from&1)!=0,(from&2)!=0);
            SaveStore a=new SaveStore(context);Path first=root.resolveSibling(a.profile());
            Path old=root.resolveSibling(".hunter-old-"+UUID.randomUUID()),stage=root.resolveSibling(".hunter-stage-"+UUID.randomUUID());
            Path journal=context.getFilesDir().toPath().resolve("save-import-journal-"+a.profile()+".json");
            Files.createDirectories(first);Files.write(first.resolve("tag"),new byte[]{10});
            Files.createDirectories(stage);Files.write(stage.resolve("tag"),new byte[]{20});
            JSONObject record=new JSONObject().put("profile",a.profile()).put("old",old.getFileName().toString())
                .put("stage",stage.getFileName().toString()).put("had_original",true);
            Files.write(journal,record.toString().getBytes(StandardCharsets.UTF_8));
            if(step>=1)SaveStore.moveDirectory(first,old);
            if(step>=2)SaveStore.moveDirectory(stage,first);
            select((next&1)!=0,(next&2)!=0);
            SaveStore b=new SaveStore(context);Path second=root.resolveSibling(b.profile());
            if(other==1){Files.createDirectories(second);Files.write(second.resolve("tag"),new byte[]{30});}
            b.recoverLocked();
            if(from!=next){
                assertTrue(Files.exists(journal));assertEquals(other==1,Files.exists(second));
                if(other==1){assertArrayEquals(new byte[]{30},Files.readAllBytes(second.resolve("tag")));Files.delete(second.resolve("tag"));Files.delete(second);}
            }
            select((from&1)!=0,(from&2)!=0);a.recoverLocked();a.recoverLocked();
            assertArrayEquals(new byte[]{(byte)(step==2?20:10)},Files.readAllBytes(first.resolve("tag")));
            assertFalse(Files.exists(journal));assertFalse(Files.exists(stage));
            Files.delete(first.resolve("tag"));Files.delete(first);
            if(Files.exists(old)){Files.delete(old.resolve("tag"));Files.delete(old);}
            cases++;
        }
        assertEquals(84,cases);
    }
}
