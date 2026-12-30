# Timbrarian

Called Timbrary before version 1.0, and NI Library Keeper before version 0.8. Backups and archives
made under those names still work.

Saves where your Native Instruments libraries are, so that a reset PC can find them again without
reinstalling each one. It also lists where your VST, VST3, CLAP, AAX and Kontakt files are.
Backups never copy your sample files or plug-ins. Those change only if you choose to move, archive
or delete libraries.

![The Back up page after a finished backup](assets/manual/backup.png)

The full manual, with screenshots, is in the app: open **Manual** in the side menu.

## Install

Run `Timbrarian-Setup-1.2.1.exe` and choose the drive and folder. The default folder is `_Timbrarian`,
on a drive that Windows isn't on if there is one. Backups are saved there too. On drive C a PC reset
can erase the app and the backups, so the installer warns about it. Uninstalling leaves backups alone.

The installer isn't digitally signed, so Windows shows an unknown publisher.

## Before a reset

1. Open Timbrarian and allow it to run as administrator.
2. Under **Locations**, click **Find my NI drives** to search every local drive for NI content, and
   untick the drives you don't want. Or add drives and folders yourself, such as `K:\`.
3. Check the folder under **Save backups in**, change the **Backup name** if you like, then click **Back up now**.

Each backup gets its own folder with the backup zip, a full report (`report.html`) and a list
for Excel (`locations.csv`). Searching and backing up only read your files. They never change them.

Keep a copy of the installer on K: too.

## After a reset

1. Install Native Access and sign in. Install Kontakt and your other NI plug-ins. Close them.
2. Install Timbrarian in the same folder again and open it. It finds the newest backup by itself.
3. Click **Find my libraries**, check the list, then click **Restore**.
4. Restart the PC and open Native Access. It may show **Install** for every library at first. Don't
   click it. Wait a minute or two until Native Access has updated its list.

If a library shows as a demo or asks for activation, use Native Access to activate it. Only if that
is no longer possible, restore again with **Also restore license and activation files** ticked.

## Clean up duplicate libraries

1. Open **Duplicates**, add the drives or folders to search, and click **Find duplicates**.
2. The libraries with the newest files come first. For each library, choose the copy to **Keep**.
   The copy your NI software uses is suggested. It is shown at the top, then the others from new to
   old.
3. For the other copies, choose **Leave**, **Archive** or **Delete**. Nothing is chosen for you.
   Or click **Archive All…** to choose Archive for every copy not marked Keep. Copies that NI
   software uses are left alone.
4. Check the list and confirm. Copies that differ from the one you keep come first in the archive
   list, because they may be another version. For your own choices, click **Review changes…** first.

- **Archive** moves a copy to `Timbrarian Archive` in a folder you choose, in a folder named
  after today's date, such as `2026-12-29`. `Original locations.txt` in each dated folder says where
  every file came from. To undo an archive, move the library folder back there. `log.csv` lists
  every change.
- **Delete** is permanent and doesn't use the Recycle Bin. A pop-up asks you to type `AGREE` before
  anything is deleted. Then every file is compared byte for
  byte with the copy you keep. If one file is missing or different, nothing is deleted.
- A copy that NI software uses can't be archived or deleted here. The **Library Actions** page can
  archive it. Only Kontakt libraries and instrument folders are searched, not plug-ins.
- Music projects, and libraries you added to Kontakt yourself, may point to a copy you remove. They
  may then ask where the samples are.

## Move or archive a library that NI software uses

Open **Library Actions** to see every library NI software is set up to use, with its size and
folder. Make a backup first, and try one library before you do more.

- **Move…** puts the library in a folder or drive you choose and points NI software to it, so it
  stays playable.
- **Archive…** puts the library in `Timbrarian Archive` in a folder you choose and takes it
  off NI's list. The library's NI records are saved in the dated folder, in a file that ends in
  `.nilibrary.json`. Keep that file: a restore needs it.
- **Restore…** puts an archived library and its records back in the old folder. **Restore to…** lets
  you choose another folder.

When the new folder is on another drive, every copied file is compared with the original before the
original is removed. If anything fails before that, the library and NI's records stay as they were.

It isn't known how Native Access reacts. It may offer to install an archived library again, and may
ask you to activate a restored one. Kontakt's browser may need a new scan to show the new folder.

## What it finds

- Libraries registered with NI software, wherever they are
- Kontakt libraries and instruments in any folder, including ones that aren't registered
- Reaktor, Maschine, Battery, Massive and NKS content, recognized by the NI signature at the start of
  each file, so files from other programs aren't mixed in
- VST, VST3, CLAP and AAX plug-ins

Files named like Kontakt instruments that don't start like one are listed in the report. They may be
damaged.

## Vendors

The lists show who made each library and plug-in. The name comes from the files themselves (`.nicnt`,
Kontakt 5 and later instruments, NKS presets, and the version details of plug-ins). If they name
nobody, the app guesses from the file and folder names and marks the guess. Click a vendor to choose
another maker or type one. Your names are saved in `vendors.json`, on this PC and next to your
backups. The library and plug-in files are never changed.

## What a backup holds

| Record | Where it comes from |
| --- | --- |
| Library registrations | `HKEY_LOCAL_MACHINE\SOFTWARE\Native Instruments` (and the 32-bit copy), `HKEY_CURRENT_USER\SOFTWARE\Native Instruments` |
| Product records | `C:\Users\Public\Documents\Native Instruments\installed_products`, `C:\Program Files\Common Files\Native Instruments\Service Center` |
| Kontakt and other NI settings | `%LOCALAPPDATA%\Native Instruments`, `%APPDATA%\Native Instruments` |
| Default VST folder | `HKEY_LOCAL_MACHINE\SOFTWARE\VST` (and the 32-bit copy) |
| Plug-in and instrument list | The chosen locations and the standard plug-in folders. Also saved as `locations.csv` |
| Windows registry file | `registry.reg`, which Windows can import without this app |

With **Include license and activation files** ticked, the backup also holds the rest of these
folders, in case Native Instruments' servers go away:

- `C:\Program Files\Common Files\Native Instruments\Service Center` and `...\NTK`
- `C:\Users\Public\Documents\Native Instruments`
- `Documents\Native Instruments` in your user folder
- `%LOCALAPPDATA%\Native Instruments` and `%APPDATA%\Native Instruments`

Keep that backup private. Instruments, samples, installers, logs and caches are left out.

**Limits of the activation files.** Native Instruments doesn't say whether activation files work on
another PC, or on the same PC after a clean install. They may be tied to this PC. The safer fallback
is a disk image of drive C, made while everything is activated, because it also keeps Windows and
the installed programs.

## How a restore works

- Each library is looked for at its old path, then at the same path on the chosen drives, then by
  folder name. If two folders have the same name, you choose with **Locate…**.
- Only libraries whose folder was found are registered. Programs such as Kontakt are listed for you
  to install, because registering them without their files would confuse Native Access.
- `.exe`, `.dll` and other program files in a backup are never put back by the app. Native Access
  installs its own.
- Files in your Documents folder are put back only if they are missing.
- The current records are saved as `before-restore-….zip` before anything is changed.
- VST plug-ins usually need their own installers after a reset. The app lists what is missing.
  In your music software, add the folders from the list to its plug-in search paths.

## If the window doesn't open

Timbrarian tries Direct3D 12, OpenGL, Vulkan and Direct3D without a graphics card, in that order, and
remembers the one that works. If none does, it shows a message. What happened is in
`%LOCALAPPDATA%\Timbrarian\startup.log`. To choose one yourself, set the environment variable
`TIMBRARIAN_RENDERER` to `dx12`, `gl`, `vulkan` or `software`.

## Build

    cargo build --release

`installer/build.sh` builds the app and its installer on Linux, and needs `nsis` and Python 3. It also
writes `THIRD-PARTY-NOTICES.txt` again.

The tests use a scratch folder and a scratch registry key, not your real records: `cargo test`.
To build on Linux, install `gcc-mingw-w64-x86-64` and add `--target x86_64-pc-windows-gnu`.

## Mac (test version)

A first test version for macOS 11 and later runs on Apple and Intel chips. It finds libraries and
plug-ins and backs up NI's records. It changes nothing on the Mac: **Restore**, **Duplicates** and
**Library Actions** are left out until the way NI keeps its records is confirmed on real Macs.
Backups can't be exchanged between Mac and Windows.

| Record | Where it comes from |
| --- | --- |
| Library registrations | `com.native-instruments.*.plist` in `/Library/Preferences` and `~/Library/Preferences` |
| Product records | `/Users/Shared/Native Instruments/installed_products`, `/Library/Application Support/Native Instruments/Service Center` |
| Kontakt and other NI settings | `~/Library/Application Support/Native Instruments` |
| Plug-ins | `VST`, `VST3`, `Components` and `CLAP` in `/Library/Audio/Plug-Ins` and `~/Library/Audio/Plug-Ins`, and Avid's folder |

`installer/build-mac.sh` builds `Timbrarian.app` on a Mac. The app isn't notarized by Apple, so macOS
blocks it the first time: open **System Settings**, **Privacy & Security**, and click **Open Anyway**.

## Donations

Timbrarian is free and open source. If it saved you time, you can support its development with a donation
on [Ko-fi](https://ko-fi.com/shawnjohnson11464). Donations are optional and don't unlock features or include support.

## License, copyright and contact

Timbrarian is free software: you can redistribute it and/or modify it under the terms of the GNU
General Public License, version 3, as published by the Free Software Foundation. It is distributed in
the hope that it will be useful, but **without any warranty**, not even the implied warranty of
merchantability or fitness for a particular purpose. The full text is in the file `LICENSE`.

Timbrarian contains other open source software. `THIRD-PARTY-NOTICES.txt` lists it with its licenses.

Source code: <https://github.com/SAJohnson53402/timbrarian>

Copyright © 2026 Shawn Johnson. Contact: timbrarian@gmail.com

**Use Timbrarian at your own risk. We are not responsible for lost libraries, data or activations.**

Timbrarian does not circumvent or supersede any licensing or activation method. You need a valid license
for every product you use.

Not made or endorsed by Native Instruments. Kontakt and Native Access are their products.
