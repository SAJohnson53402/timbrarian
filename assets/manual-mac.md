## Use at your own risk

> ! **You use Timbrarian at your own risk. We are not responsible for lost libraries, lost files, lost activations or any other damage.**

> **Timbrarian does not circumvent or supersede any licensing or activation method.** You need a valid license for every product you use.

This is a **test version for Mac**. It looks for your libraries and saves lists and records. It doesn't change your libraries, your plug-ins or the records of Native Instruments (NI).

## What this version does

| Part | On a Mac |
| --- | --- |
| Find NI libraries, Kontakt folders and plug-ins | Yes |
| **Back up** NI's records and settings | Yes |
| **Restore**, **Duplicates**, **Library Actions** | Not yet. The Windows version has them |

**A backup does not contain your instruments or samples.** A backup made on a Mac can't be used on Windows, or the other way around.

## Permissions

macOS may ask if Timbrarian may use files on another drive, or in Desktop, Documents or Downloads. Choose **Allow** for places that may hold libraries or plug-ins. If you choose **Don't Allow**, Timbrarian leaves that place out.

You can change this later in **System Settings**, under **Privacy & Security**, **Files & Folders**.

Timbrarian doesn't ask for your password.

## Back up

1. Click **Find my NI drives**, or add folders and drives yourself. The standard plug-in folders are always included.
2. Check **Save backups in**. A drive other than the Mac's own is safer.
3. Click **Back up now**.
4. Compare the **NI libraries** number with what Native Access shows as installed.

**Open the full report** shows everything that was found. Click a vendor's name to correct it.

**Include license and activation files** also saves the NI folders that hold these files. Keep that backup private, because the files belong to your account. **Don't send a backup to anyone.**

## Test report

**Save test report…** writes a text file that shows how NI's records look on your Mac. It has product names, folder and drive names, and the names of settings. Serial numbers, license data and your user name are left out.

Nothing is sent by itself. Open the file, check that you are fine with what is in it, and then send it.

## Problems and fixes

| Problem | What to do |
| --- | --- |
| macOS doesn't open the app | Open **System Settings**, **Privacy & Security**, scroll down and click **Open Anyway** |
| **NI libraries** is 0, or lower than in Native Access | Send the test report |
| The window doesn't open, or the app closes | Send the file `startup.log` from `~/Library/Application Support/Timbrarian` |

## Disclaimer, copyright and contact

**Free software.** You may use, share and change Timbrarian under the GNU General Public License, version 3, without any warranty. The source code is at `https://github.com/SAJohnson53402/timbrarian`.

**Trademarks.** Timbrarian is not made or endorsed by Native Instruments. Native Instruments, Kontakt and Native Access are names of Native Instruments and its products.

Copyright © 2026 Shawn Johnson. Contact: timbrarian@gmail.com
