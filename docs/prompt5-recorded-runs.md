# Prompt 5 recorded runs

Recorded on 2026-12-19 on the project filesystem under `target/tmp`
(ext4; GIO Trash refuses system-internal mounts such as `/tmp`).

Commands and results:

## Automated recorded runs (real pack binary, `--json`)

`cargo test -p ittai-tools-files --test recorded -- --nocapture`

- `renamer_recorded_apply_and_undo`: temp folder with `IMG One.JPG` and
  `IMG Two.JPG`. Flags: `--find=IMG --replace=photo --prefix=trip- --number
  --start=1 --padding=2 --case=lower --apply`. Result: 2 operations,
  files renamed to `01_trip-photo one.JPG` and `02_trip-photo two.JPG`.
  `--undo=<plan_id>` returned `undo.complete = true` and the tree matched
  the original exactly.
- `organizer_recorded_apply_and_undo`: temp folder with `holiday.jpg`,
  `report.pdf`, `notes.txt` and an existing `Images` folder. Default rules
  dry run then `--apply`. Result: `Images/holiday.jpg`,
  `Documents/report.pdf`, `Documents/notes.txt`; only the missing
  `Documents` folder was created. `--undo=<plan_id>` returned
  `undo.complete = true`; moves were reversed and the created folder was
  removed, so the tree matched the original exactly.
- `duplicates_recorded_apply_to_trash_and_undo`: temp folder with two
  identical files and one different file, `--min-size=1 --threads=2
  --keep=newest --apply` with a temporary `XDG_DATA_HOME`. Result: 1
  group, 1 Trash operation, one copy removed from the folder, the other
  copy kept. `--undo=<plan_id>` returned `undo.complete = true` and both
  copies were restored from Trash.
- `folder_size_recorded_scan`: temp folder with `big/nested/blob.bin`
  (4096 bytes) and `small.txt` (10 bytes), `--threads=2`. Result:
  `total_size = 4106`, `file_count = 2`, largest file `blob.bin`.

Test result: 4 passed, 0 failed.

## Folder Size Analyzer with one million files

`cargo test -p ittai-files-logic --test million_files -- --nocapture`

```
created 1000000 files in 16.9s at .../target/tmp/files-million/million
scanned 1000000 files, 1 folders, 1000000 bytes in 4.24s with 143 progress updates
test scans_a_million_files_with_progress ... ok
```

The scan ran on the worker pool off the GTK main thread and reported
progress every 30 ms while it walked. The test generated the million-file
directory in the temp folder and removed it afterwards.

## File operation property tests

`cargo test -p ittai-fileops` (with `--nocapture` for the property tests):

- 7 unit tests: rename/move/swap/case plan apply and undo, cycle temp
  rename, refusal without confirmation or with blocking issues, cancel
  partial state and undo, folder creation and undo.
- `random_rename_move_plans_restore_tree`: restored 150 random trees exactly.
- `random_trash_plans_restore_tree_in_child_with_temp_home`: restored 30
  random Trash trees exactly in a child process with a temporary
  `XDG_DATA_HOME`.

## Other recorded checks

- `tools/files-logic` unit tests: 25 passed (renamer, organizer rules and
  criteria, duplicate grouping/selection/cancel, folder sizes, treemap
  layout, EXIF parsing, headless JSON).
- `python3 scripts/generate-icons.py`: wrote 34 glyphs, 34 symbolic icons,
  34 tool tiles, including `rename`, `organize`, `duplicates` and
  `folder-size`.
