## Use at your own risk

> ! **You use Timbrarian at your own risk. We are not responsible for lost libraries, lost files, lost activations or any other damage.** Timbrarian moves and deletes large folders and changes the records that Native Instruments (NI) software depends on. Keep your own copy of anything you can't download again.

> **Timbrarian does not circumvent or supersede any licensing or activation method.** You need a valid license for every product you use, and Native Instruments or the library's maker decides whether it is activated.

## What Timbrarian does

Timbrarian remembers where your NI libraries and plug-ins are, so that a reset PC can find them again without downloading every library. It can also tidy up libraries that take too much space.

| Page | What it's for | Does it change your files? |
| --- | --- | --- |
| **Back up** | Saves where your libraries and plug-ins are, with NI's records and settings | No |
| **Restore** | Puts the records back after a PC reset | Changes NI's records and settings, not your libraries |
| **Duplicates** | Finds libraries stored in more than one place | Only when you archive or delete a copy |
| **Library Actions** | Moves, archives and restores libraries NI software uses | Yes, one library at a time |

**A Timbrarian backup does not contain your instruments or samples.** If a drive fails, Timbrarian can't bring its libraries back.

## Before you start

You need a 64-bit Windows 10 or 11 PC and an account that can approve administrator requests. NI's list of libraries is in a part of Windows that only an administrator can change.

1. Open the installer, `Timbrarian-Setup`, and choose **Yes** when Windows asks for permission. Windows shows an unknown publisher, because the app isn't digitally signed.
2. If Windows shows “Windows protected your PC”, choose **More info**, then **Run anyway**. Do this only if you got the file from us.
3. Choose the drive and folder. The suggested folder is `_Timbrarian`, on a drive that Windows isn't on if you have one. Backups are saved there too.
4. Open Timbrarian from the Start menu, and choose **Yes** again.
5. Make a backup before you use any other page.

> ! **Don't install on drive C if you have another drive.** A PC reset can erase drive C, with Timbrarian and all your backups. The installer warns you if you choose it.

To update, run the newer installer. To remove the app, use **Installed apps** in Windows Settings. Your backups, archives and libraries stay where they are.

Close Kontakt, Native Access and your music software before you restore, move, archive or delete. Timbrarian checks for open NI programs, but it can't recognize every music program.

## Back up

Make a backup before a PC reset, and again whenever you add or move libraries.

1. Open **Back up**.
2. Under **Locations**, add the drives or folders that hold your libraries and plug-ins. **Find my NI drives** searches every local drive for you. The standard Windows plug-in folders are always included.
3. Check **Save backups in**. It starts as the folder Timbrarian is installed in. Choose a drive that the reset won't erase, so not drive C.
4. Change the **Backup name** if you like. The name is normally the date and time. **Use the default** brings it back.
5. Click **Back up now**.
6. Compare the **NI libraries** number with what Native Access shows as installed.

![The Back up page after a finished backup, with the number of libraries and plug-ins found](backup)

Keep the installer on the same drive as the backup, so that you have it after a reset.

Each backup has its own folder, with the name you chose. Two backups can't have the same name. Restore finds a backup by any name and shows its date. **Open the full report** shows everything that was found, and **Save list for Excel…** saves the list as a file.

### License and activation files

**Include license and activation files** is ticked at first. It also saves the NI folders that hold these files, for the case that NI's servers are no longer available.

These files are copies of what is already on your PC. They don't create, extend or replace a license. NI doesn't say whether they work after a clean Windows install or on another PC, so don't count on them. Keep the backup private, because the files belong to your account.

## Restore after a PC reset

Timbrarian puts back NI's records for the libraries it can find. Kontakt and other programs still need their own installers.

1. Install Native Access and sign in.
2. Install Kontakt and your other NI programs and plug-ins. Then close them all.
3. Install Timbrarian again in the same folder, then open it. It finds the newest backup by itself and opens **Restore**. For another one, use the list or **Open another…**.
4. Under **Locations**, add the drives that hold your libraries. A new drive letter or folder is fine.
5. Click **Find my libraries** and check the list.
6. Click **Restore selected**, then **Restore**.
7. Restart the PC and open Native Access.
8. Wait a minute or two while Native Access updates its list.

> ! **At first, Native Access may show “Install” for every library. Don't click it.** The libraries show as installed once Native Access has updated.

![The Restore page with four libraries found in a new folder and one not found](restore)

| Status | What it means | What to do |
| --- | --- | --- |
| **Found** | The library is in its old place | Nothing |
| **Found, moved** | The library is in another place, shown under Location | Check that the folder is right |
| **Already set up** | NI software already knows the library | Nothing |
| **Found twice** | More than one folder has this name | Click **Locate…** and choose the right one |
| **Not found** | No folder with this name is in the locations | Add its drive, or click **Locate…** |

Timbrarian saves the current records before it changes them, in a folder whose name starts with `before-restore`.

**Also restore license and activation files** is not ticked at first. Try activating in Native Access first. Use this option only if Native Access can't activate your products online. It puts your own saved files back and does not get around activation, so NI software may still ask you to activate.

## Duplicates

This page finds Kontakt libraries that are stored in more than one place. Nothing changes until you review the list and confirm.

1. Open **Duplicates** and add the drives or folders to search.
2. Click **Find duplicates**.
3. For each library, choose the copy to **Keep**. Timbrarian suggests the copy NI software uses, or else the one with the most files.
4. For every other copy, choose **Leave**, **Archive** or **Delete**.
5. Click **Review changes…**, check every line, and confirm.

![The Duplicates page with two libraries that have extra copies](dup)

The kept copy is at the top of each library, followed by the others from newest to oldest. *Used by Native Instruments software* marks the copy NI is set up to use. That copy can't be archived or deleted on this page.

### Archive All

**Archive All…** chooses Archive for every copy you don't keep, then opens the review window. Copies that NI software uses are left alone.

Look at the orange group first. Those copies differ from the one you keep, so they may be a newer version or hold instruments you saved yourself.

![The review window, with a copy that differs from the kept one listed first in orange](review)

### Archive or Delete

|  | Archive | Delete |
| --- | --- | --- |
| What happens | The copy moves to `Timbrarian Archive`, in a folder you choose | The copy is erased |
| Can you undo it? | Yes, move the folder back | **No. It does not go to the Recycle Bin** |
| When it's possible | Any copy NI software doesn't use | Only when everything in it is also in the copy you keep |
| Frees space on that drive? | Only if the archive is on another drive | Yes |

Before a delete, a second window asks you to type **AGREE** in capital letters. Timbrarian then compares every file, byte for byte, with the copy you keep. If one file differs or is missing, it deletes nothing from that copy.

![The window that asks you to type AGREE before a delete](agree)

## Library Actions

This page lists the libraries NI software uses. You can move one to another drive, or archive it to save space and restore it later. **Make a new backup first, and try one small library before you do more.**

![The Library Actions page with five libraries](actions)

### Move a library

1. Click **Move…** next to the library and choose the new drive or folder.
2. Check **From** and **To**, then click **Move**.

NI software is pointed to the new folder, so the library stays playable.

### Archive a library

1. Click **Archive…** and choose where to keep the archive.
2. Check the window, then click **Archive**.

![The window that confirms an archive, with its From and To folders](archive)

The library comes off NI's list. Projects that use it won't find its sounds until you restore it.

The library's NI records are saved in the archive, in a file that ends in `.nilibrary.json`. **Don't delete, rename or move that file.** Timbrarian needs it to restore the library.

### Restore an archived library

1. Find the library under **Archived libraries**. If it isn't there, click **Look in another folder…** and choose the folder that holds the archive.
2. Click **Restore…** for its old folder, or **Restore to…** for another one.
3. Check the window, then click **Restore**.
4. Open Native Access and Kontakt to check the library.

![The Library Actions page with one archived library and its Restore buttons](archived)

When a library goes to another drive, Timbrarian compares every copied file with the original before it removes the original. If something fails before that, the library and NI's records stay as they were.

## Vendors

Timbrarian shows who made each library and plug-in on **Back up**, **Duplicates** and **Library Actions**. It looks in this order:

1. The name you entered yourself.
2. The name inside the library's or plug-in's own files.
3. A guess from the file and folder names, using a list of known makers. If no known maker fits, the guess is the name of the folder around it.

A guess is in italics and says *(guess)*. **Unknown** means that nothing named a vendor.

### Change a vendor

1. Click the vendor's name, or **Unknown**, in the list.
2. Type a name, or choose a known maker. Typing makes the list shorter.
3. Click **Save**.

![The window to change a vendor, with a list of known makers](vendor)

**Undo my change** in the same window goes back to what Timbrarian found.

Timbrarian keeps your names in its own file, on this PC and next to your backups. It never changes the library or the plug-in. A name you enter counts for every library folder with the same name, and for the VST, VST3, CLAP and AAX forms of one plug-in.

On **Back up** and **Library Actions**, type a vendor in **Find** to see only that vendor. The list for Excel has the vendor too, and a column that says if it was read from a file, guessed or entered by you.

## Limits and caveats

**Licensing**

- Timbrarian does not circumvent or supersede any licensing or activation method. It can't activate a product.
- NI software may ask you to activate again after a PC reset, a move or a restore.
- Saved activation files may not work after a clean install or on another PC.

**Backups**

- A backup holds locations, records and settings. It never holds instruments, samples or plug-ins.
- Kontakt, Reaktor and other programs are listed but not restored. Install them with Native Access.
- VST, VST3, CLAP and AAX plug-ins usually need their own installers after a reset. Timbrarian lists the missing ones.
- A backup shows one moment. Libraries you add or move later aren't in it.

**Vendors**

- Many files name no vendor, and some name the wrong one. Check a guess before you rely on it.
- The name in a file is what its maker or the last person who saved it wrote there.

**NI software**

- Timbrarian was not tested with every NI product, version or PC. A restore on a fresh Windows system has worked on one real PC, in both Native Access and Kontakt. NI didn't ask for activation there, but it may on yours.
- Native Access may offer to install an archived library again. Don't accept if you plan to restore it from the archive.
- Kontakt's browser may need a new scan before it shows a new folder.
- NI can change how its software keeps records at any time, and Timbrarian may then stop working as described.

**Moving, archiving and deleting**

- Music projects may ask where the samples are after a library moves.
- Libraries you added to Kontakt yourself may not have the NI mark. Check them before you archive or delete a copy.
- An archive is not a second copy. If its drive fails, the library is lost.
- Don't close Timbrarian, unplug a drive or turn off the PC during a move, archive, restore or delete.
- Duplicates finds Kontakt libraries and instrument folders, not plug-ins.

## Problems and fixes

| Problem | What to do |
| --- | --- |
| The window doesn't open at once | Wait up to a minute. Timbrarian tries other ways to draw its window if the graphics driver has a problem, and remembers the one that works |
| **Timbrarian could not open its window** | Update the graphics driver. If that doesn't help, send us the log file named in the message |
| Nothing appears at all, not even a message | Security software may have blocked Timbrarian. Look in its history, and allow the app |
| **Close these programs first** | Close the programs in the list, then click **Check again** |
| **… is in use by another program** | Close your music software. If that doesn't help, restart the PC and try again |
| **There is not enough free space on that drive** | Choose another drive, or free some space |
| **Folder not found** in Library Actions | Connect the drive, then click **Refresh the lists** |
| **Move…** and **Archive…** are gray | Point at the button to read why |
| **NI already lists …** when you restore | NI software already uses another copy. Remove that one in Native Access first |
| A backup isn't in the list | Click **Open another…** and choose its zip file |
| Native Access shows **Install** for every library after a restore | Wait a minute or two, and don't click **Install**. Native Access is still updating its list |
| Native Access still shows a library as missing after that | Restart the PC. If that doesn't help, use Native Access to locate the library's folder |
| **The old files could not all be removed** | The library is safe in its new folder. Delete the old folder yourself after you check that the library plays |

## Files Timbrarian makes

| Name | What it holds |
| --- | --- |
| `_Timbrarian\backup-…`, or the name you chose | One backup: the zip file, `report.html` and `locations.csv` |
| `_Timbrarian\vendors.json` | The vendor names you entered |
| `_Timbrarian\before-restore-…` | NI's records as they were before a restore |
| `%LOCALAPPDATA%\Timbrarian\startup.log` | What happened the last time the app was opened, for solving problems |
| `Timbrarian Archive\2026-12-30` | Everything archived on that date |
| `Original locations.txt` | In each dated archive folder: where every file came from |
| `….nilibrary.json` | An archived library's NI records, needed to restore it |
| `log.csv` | In the archive folder: each archive and delete, with its date |

Version 1.0 saved backups in a folder named `Timbrarian`. Before that the app was called Timbrary, and NI Library Keeper earlier still. Timbrarian finds backups in the folders `Timbrarian`, `Timbrary` and `NI Library Keeper`, and archives in `Timbrary Archive` and `NI Library Keeper Archive`, so keep those names.

## Donations

Timbrarian is free and open source. If it saved you time, you can support its development with a donation. Click **Donate** in the side menu. It opens `ko-fi.com/shawnjohnson11464` in your browser, where Ko-fi handles the payment. Timbrarian never sees your payment details.

Donations are optional. They don't unlock features or include support.

## Disclaimer, copyright and contact

**Use at your own risk.** Timbrarian is provided as it is, without any warranty. You are responsible for your own copies of your libraries, projects and licenses. We are not responsible for lost libraries, lost data, lost activations, lost work or any other damage that comes from using Timbrarian or from not being able to use it.

**Free software.** You may use, share and change Timbrarian under the GNU General Public License, version 3. `LICENSE.txt` in the install folder has the full text, and `THIRD-PARTY-NOTICES.txt` lists the other open source software in the app. The source code is at `https://github.com/SAJohnson53402/timbrarian`.

**Licensing.** Timbrarian does not circumvent or supersede any licensing or activation method. The license terms of Native Instruments and of each library's maker still apply.

**Trademarks.** Timbrarian is not made or endorsed by Native Instruments. Native Instruments, Kontakt and Native Access are names of Native Instruments and its products.

Copyright © 2026 Shawn Johnson. Contact: timbrarian@gmail.com
