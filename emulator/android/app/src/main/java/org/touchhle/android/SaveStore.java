/* SPDX-License-Identifier: MPL-2.0 */
package org.touchhle.android;

import android.content.Context;
import android.net.Uri;
import org.json.JSONObject;
import java.io.*;
import java.math.BigInteger;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.time.Instant;
import java.util.*;
import java.util.stream.Stream;

/** A transfer is bound to the profile selected at the beginning of the operation. */
final class SaveStore {
    static final String SCHEMA="hunter-game-save-debug-v1";
    static final long MAX_FILE=128L*1024*1024,MAX_TOTAL=512L*1024*1024;
    private static final int KEEP=20;
    private static final String UUID_PATTERN="[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}";
    private static final String BACKUP_SUFFIX="[0-9]+-"+UUID_PATTERN+"\\.zip";
    private final Context context;
    private final String campaign,profile;
    private final Path parent,root,backups,journal,legacy,boundLegacy;
    private final boolean selected;
    private final CheckpointVerifier verifier;
    private final GameStore games;

    SaveStore(Context context)throws IOException { this(context,false); }
    SaveStore(Context context,boolean selectedProfile)throws IOException {
        this(context,selectedProfile,CheckpointVerifier::checkGame);
    }
    SaveStore(Context context,boolean selectedProfile,CheckpointVerifier verifier)throws IOException {
        this.context=context;
        this.verifier=verifier;
        games=new GameStore(context);
        File external=context.getExternalFilesDir(null);
        if(external==null)throw new IOException("Save storage is unavailable");
        selected=selectedProfile;
        campaign=ModOptions.campaignProfile(context);
        profile=selected ? ModOptions.selectedProfile(context) : campaign;
        if(!knownProfile(profile))throw new IOException("Unsupported save profile");
        parent=external.toPath().resolve("touchHLE_sandbox");
        root=parent.resolve(profile);
        Path internal=context.getFilesDir().toPath();
        backups=internal.resolve("profile-backups").resolve(profile);
        journal=internal.resolve("save-import-journal-"+profile+".json");
        boundLegacy=internal.resolve("confirmed-legacy-import-"+profile+".json");
        legacy=internal.resolve(campaign.equals(IpaInspector.BUNDLE)?"save-import-journal.json":"save-import-journal-expansion.json");
    }
    static boolean knownProfile(String id) {
        return id!=null && id.matches("pockettrend\\.hunterisland(?:-(?:roguelike|test|level1|triple99)-v1)?(?:-expansion)?");
    }
    static String label(String id) {
        if(id==null)return "Older backup (profile unknown)";
        String mode=id.contains("-roguelike-")?"Roguelike":id.contains("-test-")?"Full collection":
            id.contains("-level1-")?"Level 1 collection":id.contains("-triple99-")?"Level 99 collection":"Campaign";
        return mode+(id.endsWith("-expansion")?" · Expansion":" · Original");
    }
    String profile(){return profile;}
    private void stopped()throws IOException {
        if(MainActivity.gameThreadRunning())throw new IOException("Close the game and reopen the launcher first.");
        if(!campaign.equals(ModOptions.campaignProfile(context)) || (selected && !profile.equals(ModOptions.selectedProfile(context))))
            throw new IOException("The selected campaign changed. Please start the operation again.");
        if(Files.isSymbolicLink(parent)||Files.isSymbolicLink(root))throw new IOException("Invalid profile directory");
    }
    private void copyToUri(Path from,Uri to)throws Exception {
        try(InputStream in=Files.newInputStream(from);OutputStream out=context.getContentResolver().openOutputStream(to,"wt")){
            if(out==null)throw new IOException("Could not open the export destination");
            byte[] buf=new byte[16384];for(int n;(n=in.read(buf))!=-1;)out.write(buf,0,n);
        }
    }
    void exportCurrent(Uri uri)throws Exception {
        games.exclusive(()->{
            stopped();recoverLocked();
            Path temp=File.createTempFile("save-",".partial",context.getCacheDir()).toPath();
            try{
                SaveArchive.write(root,profile,temp,true);stopped();copyToUri(temp,uri);
            }finally{Files.deleteIfExists(temp);}
            return null;
        });
    }
    void exportLatestBackup(Uri uri)throws Exception {
        games.exclusive(()->{
            stopped();File latest=latestBackup();
            if(latest==null)throw new IOException("There is no pre-import checkpoint for this campaign.");
            SaveArchive.Summary check=SaveArchive.read(latest.toPath(),null,true);
            if(!profile.equals(check.profile))throw new IOException("Backup belongs to a different profile");
            copyToUri(latest.toPath(),uri);return null;
        });
    }
    // Called only for names matched by BACKUP_SUFFIX. Existing archives use epoch milliseconds.
    private static BigInteger backupNumber(String type,File file){
        String name=file.getName();
        int start=("HunterIsland-"+type+"-").length();
        return new BigInteger(name.substring(start,name.indexOf('-',start)));
    }
    private File[] sortedBackups(String type){
        java.util.regex.Pattern owned=java.util.regex.Pattern.compile("HunterIsland-"+type+"-"+BACKUP_SUFFIX);
        File[] files=backups.toFile().listFiles(f->owned.matcher(f.getName()).matches()
            && Files.isRegularFile(f.toPath(),LinkOption.NOFOLLOW_LINKS));
        if(files==null)return new File[0];
        Arrays.sort(files,Comparator.<File,BigInteger>comparing(f->backupNumber(type,f))
            .thenComparing(File::getName).reversed());
        return files;
    }
    File latestBackup(){
        File[] files=sortedBackups("before-import");
        return files.length==0?null:files[0];
    }
    // Never assign one of the older shared backups to a campaign by guesswork.
    File[] legacyCopies(){
        Path dir=context.getFilesDir().toPath().resolve(campaign.equals(IpaInspector.BUNDLE)?"save-backups":"save-backups-expansion");
        File[] all=dir.toFile().listFiles((d,n)->n.startsWith("HunterIsland-before-import-") && n.endsWith(".zip"));
        if(all==null)return new File[0];
        Arrays.sort(all,Comparator.comparing(File::getName).reversed());return all;
    }
    void exportLegacy(String name,Uri uri)throws Exception{
        games.exclusive(()->{
            stopped();
            for(File f:legacyCopies())if(f.getName().equals(name)){
                if(!Files.isRegularFile(f.toPath(),LinkOption.NOFOLLOW_LINKS))break;
                copyToUri(f.toPath(),uri);return null;
            }
            throw new IOException("The selected older backup is unavailable.");
        });
    }
    private Path backup()throws Exception{
        if(!Files.exists(root) || SaveArchive.files(root).isEmpty())return null;
        Files.createDirectories(backups);
        Path temp=Files.createTempFile(backups,"save-",".partial");
        try{
            SaveArchive.Summary data=SaveArchive.write(root,profile,temp,false);
            String kind=data.slots.isEmpty()||data.incomplete?"previous-files":"before-import";
            if(kind.equals("before-import"))SaveArchive.read(temp,null,true);
            File[] previous=sortedBackups(kind);
            if(previous.length!=0){
                try {
                    SaveArchive.Summary last=SaveArchive.read(previous[0].toPath(),null,kind.equals("before-import"));
                    if(profile.equals(last.profile)&&last.digests.equals(data.digests)
                            && last.times.equals(data.times))return previous[0].toPath();
                } catch(Exception damaged) {
                    // The new copy is still needed. Do not remove the unreadable file here.
                }
            }
            // Keep the existing journal format. Advance even on equal or decreasing clock readings.
            BigInteger number=BigInteger.valueOf(Instant.now().toEpochMilli()).max(BigInteger.ZERO);
            if(previous.length!=0)number=number.max(backupNumber(kind,previous[0]).add(BigInteger.ONE));
            Path to=backups.resolve("HunterIsland-"+kind+"-"+number+"-"+UUID.randomUUID()+".zip");
            Files.move(temp,to,StandardCopyOption.ATOMIC_MOVE);
            return to;
        }finally{Files.deleteIfExists(temp);}
    }
    private void finishBackup(Path previous,Path old){
        // Failure to reclaim private storage must not turn a committed import into a failed one.
        try{
            if(previous==null){
                if(Files.isDirectory(old,LinkOption.NOFOLLOW_LINKS) && SaveArchive.files(old).isEmpty())removeTree(old,".hunter-old-");
                return;
            }
            SaveArchive.Summary data=SaveArchive.read(previous,null,false);
            if(!profile.equals(data.profile))return;
            Map<String,Path> files=SaveArchive.files(old);
            if(!files.keySet().equals(data.digests.keySet()))return;
            for(Map.Entry<String,Path> f:files.entrySet()){
                JSONObject actual=SaveArchive.record(f.getValue());
                if(!data.digests.get(f.getKey()).equals(actual.getString("sha256"))
                        || !Objects.equals(data.times.get(f.getKey()),actual.getLong("mtime_ns")))return;
            }
            removeTree(old,".hunter-old-");
            for(String type:new String[]{"before-import","previous-files"}){
                File[] filesByDate=sortedBackups(type);
                for(int i=KEEP;i<filesByDate.length;i++){
                    Path p=filesByDate[i].toPath();
                    if(!p.equals(previous)&&Files.isRegularFile(p,LinkOption.NOFOLLOW_LINKS)) Files.deleteIfExists(p);
                }
            }
        }catch(Exception keepUnverifiedCopy){android.util.Log.w("SaveStore","Previous files retained for manual recovery");}
    }
    private void writeJournal(JSONObject state)throws Exception{
        Path temp=Files.createTempFile(journal.getParent(),"save-import-",".partial");
        try{
            try(FileOutputStream out=new FileOutputStream(temp.toFile())){
                out.write(state.put("profile",profile).toString().getBytes(StandardCharsets.UTF_8));out.getFD().sync();
            }
            Files.move(temp,journal,StandardCopyOption.ATOMIC_MOVE);
        }finally{Files.deleteIfExists(temp);}
    }
    private Path ownedSibling(String value,String prefix)throws IOException{
        if(!value.matches(java.util.regex.Pattern.quote(prefix)+UUID_PATTERN))throw new IOException("Corrupt save recovery journal");
        Path p=parent.resolve(value);
        if(Files.isSymbolicLink(p))throw new IOException("Invalid recovery folder");
        return p;
    }
    private JSONObject readJournal(Path file)throws Exception{
        if(!Files.isRegularFile(file,LinkOption.NOFOLLOW_LINKS)||Files.size(file)>4096)throw new IOException("Corrupt save recovery journal");
        JSONObject state=new JSONObject(new String(Files.readAllBytes(file),StandardCharsets.UTF_8));
        ownedSibling(state.getString("old"),".hunter-old-");
        ownedSibling(state.getString("stage"),".hunter-stage-");
        if(!(state.get("had_original") instanceof Boolean))throw new IOException("Missing recovery state");
        if(state.has("profile")&&!profile.equals(state.getString("profile")))throw new IOException("Journal belongs to a different campaign");
        return state;
    }
    boolean ambiguousLegacy(){
        return profile.equals(campaign)&&!campaign.equals(IpaInspector.BUNDLE)&&Files.exists(legacy);
    }
    void confirmLegacyProfile()throws Exception{
        games.exclusive(()->{
            stopped();
            if(!ambiguousLegacy() || Files.exists(journal))throw new IOException("Recovery state changed");
            readJournal(legacy);
            if(Files.exists(boundLegacy))throw new IOException("Recovery already pending for this campaign");
            // Atomic choice survives a second interruption without duplicating the journal.
            Files.move(legacy,boundLegacy,StandardCopyOption.ATOMIC_MOVE);
            recoverLocked();return null;
        });
    }
    // A just-closed file may still be busy on the storage provider. Retry
    // only a denied rename of the same, untouched pair, never a partial
    // import or an operation that would replace an existing destination.
    static void moveDirectory(Path from,Path to)throws IOException{
        if(!Objects.equals(from.getParent(),to.getParent()))throw new IOException("Invalid profile move");
        for(int attempt=0;;attempt++){
            if(!Files.isDirectory(from,LinkOption.NOFOLLOW_LINKS)
                    || !Files.notExists(to,LinkOption.NOFOLLOW_LINKS))
                throw new IOException("The profile changed during transfer");
            try{
                Files.move(from,to,StandardCopyOption.ATOMIC_MOVE);
                return;
            }catch(AccessDeniedException busy){
                if(attempt>=5)throw busy;
                try{Thread.sleep(20L<<attempt);}
                catch(InterruptedException stopped){
                    Thread.currentThread().interrupt();
                    throw new IOException("Profile transfer interrupted",stopped);
                }
            }
        }
    }
    void recoverLockedUnderLock()throws Exception{
        games.exclusive(()->{recoverLocked();return null;});
    }
    void recoverLocked()throws Exception{
        stopped();
        Path file=Files.exists(journal)?journal:boundLegacy;
        if(!Files.exists(file)){
            if(!profile.equals(campaign)||!Files.exists(legacy))return;
            if(ambiguousLegacy())throw new IOException("An older interrupted import has no campaign ID. Choose the original destination and use Recover interrupted import.");
            file=legacy;
        }
        JSONObject state=readJournal(file);
        if(file.equals(journal)&&!state.has("profile"))throw new IOException("Missing campaign ID in recovery journal");
        Path old=ownedSibling(state.getString("old"),".hunter-old-"),stage=ownedSibling(state.getString("stage"),".hunter-stage-");
        if(!Files.exists(root)&&Files.isDirectory(old,LinkOption.NOFOLLOW_LINKS))moveDirectory(old,root);
        if(!Files.exists(root)&&!state.getBoolean("had_original"))Files.createDirectories(root);
        if(!Files.isDirectory(root,LinkOption.NOFOLLOW_LINKS))throw new IOException("The import was interrupted. Restore the most recent backup.");
        // A crash after publication may leave both directories. Reclaim the old
        // one only if this profile's journal and a complete verified archive agree.
        if(file.equals(journal) && Files.isDirectory(old,LinkOption.NOFOLLOW_LINKS)){
            String backup=state.optString("backup","");
            if(backup.matches("HunterIsland-(before-import|previous-files)-"+BACKUP_SUFFIX))
                finishBackup(backups.resolve(backup),old);
        }
        removeTree(stage,".hunter-stage-");Files.delete(file);
    }
    private void removeTree(Path p,String prefix)throws IOException{
        if(!p.getParent().equals(parent)||!p.getFileName().toString().startsWith(prefix)||Files.isSymbolicLink(p))throw new IOException("Invalid temporary folder");
        if(Files.exists(p,LinkOption.NOFOLLOW_LINKS))try(Stream<Path> entries=Files.walk(p)){
            for(Path file:entries.sorted(Comparator.reverseOrder()).toArray(Path[]::new))Files.delete(file);
        }
    }

    final class Pending implements AutoCloseable {
        private final Path archive;
        final SaveArchive.Summary summary;
        private boolean used;
        boolean previous;
        Pending(Path archive,SaveArchive.Summary summary){this.archive=archive;this.summary=summary;}
        String description(){
            return "Source: "+label(summary.profile)+"\nSlots: "+String.join(", ",summary.slots)
                +"\nDestination: "+label(profile)+"\n\nThe entire destination will be replaced. Existing files are backed up first.";
        }
        int commit()throws Exception{
            if(used)throw new IOException("This transfer has already ended");
            used=true;
            return games.exclusive(()->{
                stopped();recoverLocked();Files.createDirectories(parent);
                Path stage=parent.resolve(".hunter-stage-"+UUID.randomUUID());
                Files.createDirectory(stage);
                try{
                    SaveArchive.Summary checked=SaveArchive.read(archive,stage,true);
                    if(!Objects.equals(summary.profile,checked.profile)||!summary.digests.equals(checked.digests)
                            || !summary.times.equals(checked.times))throw new IOException("The selected backup changed");
                    verifier.validate(games,stage);
                    stopped();
                    Path saved=backup();
                    previous=saved!=null&&saved.getFileName().toString().startsWith("HunterIsland-before-import-");
                    Path old=parent.resolve(".hunter-old-"+UUID.randomUUID());
                    stopped();
                    writeJournal(new JSONObject().put("old",old.getFileName().toString())
                        .put("backup",saved==null?"":saved.getFileName().toString())
                        .put("stage",stage.getFileName().toString()).put("had_original",Files.exists(root)));
                    try{
                        if(Files.exists(root))moveDirectory(root,old);
                        moveDirectory(stage,root);
                    }catch(Exception failure){
                        if(!Files.exists(root)&&Files.exists(old))moveDirectory(old,root);
                        throw failure;
                    }
                    finishBackup(saved,old);
                    Files.delete(journal);
                    return checked.guestFiles;
                }finally{if(!Files.exists(journal))removeTree(stage,".hunter-stage-");}
            });
        }
        @Override public void close(){
            used=true;
            try{Files.deleteIfExists(archive);}catch(IOException ignored){archive.toFile().deleteOnExit();}
        }
    }
    Pending prepare(Uri uri)throws Exception{
        if(!profile.equals(campaign))throw new IOException("Choose a regular campaign for import.");
        stopped();
        Path archive=File.createTempFile("save-import-",".zip",context.getCacheDir()).toPath();
        try{
            try(InputStream in=context.getContentResolver().openInputStream(uri);OutputStream out=Files.newOutputStream(archive)){
                if(in==null)throw new IOException("Could not read the backup");
                byte[] b=new byte[16384];long size=0;
                for(int n;(n=in.read(b))!=-1;){
                    size+=n;if(size>MAX_TOTAL)throw new IOException("Backup is too large");
                    out.write(b,0,n);
                }
            }
            SaveArchive.Summary summary=SaveArchive.read(archive,null,true);
            stopped();return new Pending(archive,summary);
        }catch(Exception failure){Files.deleteIfExists(archive);throw failure;}
    }
    int importSave(Uri uri)throws Exception{try(Pending pending=prepare(uri)){return pending.commit();}}
}
