# Known limitations

- Hunter Island 2.02 is the verified game version. Other versions are untested.
- The full story and every monster ability have not been verified.
- Loading or audio interruptions may occur when entering or leaving battles.
- The stock 2.02 save picker requests a missing menu sound (`woosh.m4a`).
  For this resource only, the emulator supplies a short synthesized swipe in
  memory. A copy of the game that provides the sound keeps its own recording.
- Android iPhone Retina is experimental. Other graphics drivers may behave
  differently from those used on the Pixel 7a.
- Some towns and menus need further hit-target testing.
- The real-money shop and original online features have not been restored.
  The optional silver exchange provides a local way to obtain gold.
- Saves are normal checkpoints. An ongoing battle cannot be exported as an
  emulator savestate.
- The portable Windows launcher can include saves in a diagnostic export when
  explicitly selected. It currently has no button for importing phone saves.
- The [Windows on Arm compatibility build](WINDOWS-ON-ARM.md) is awaiting a
  hardware test of the exact package on Snapdragon.
- VALIDATION.md records the scope of verification for this release. Historical
  device tests do not establish complete testing of the current binary.
- The native tournament rewards list now uses localized text for the heading
  and close control. The emulator clips rectangular views to their parents.
  Angled layers use a bounding rectangle and rounded corners remain approximate.
  Some game artwork, such as lettering baked into the prize wheel, retains
  the original language.
