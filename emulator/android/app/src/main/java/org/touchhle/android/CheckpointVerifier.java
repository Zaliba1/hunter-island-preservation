/* SPDX-License-Identifier: MPL-2.0 */
package org.touchhle.android;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;

/** Native parsing runs on the private staging copy before any user directory moves. */
interface CheckpointVerifier {
    void validate(GameStore game, Path staging) throws Exception;

    static void checkGame(GameStore game, Path staging) throws Exception {
        byte[] ipa=game.checkedCopy().getAbsolutePath().getBytes(StandardCharsets.UTF_8);
        byte[] root=staging.toAbsolutePath().toString().getBytes(StandardCharsets.UTF_8);
        try {
            System.loadLibrary("SDL2");
            System.loadLibrary("touchHLE");
            if(!NativeSaveCheck.verify(ipa,root))throw new IOException("This backup contains an unreadable checkpoint. Your current save is unchanged.");
        } catch(LinkageError error) {
            throw new IOException("The save reader could not start. No game files were replaced.",error);
        }
    }
}

final class NativeSaveCheck {
    private NativeSaveCheck(){}
    static native boolean verify(byte[] ipa,byte[] staging);
}
