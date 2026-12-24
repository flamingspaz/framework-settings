// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Controls
import QtTest
import ".."

Item {
    id: testRoot
    width: 800
    height: 760

    QtObject {
        id: mockBackend
        property bool scheduleEnabled: true
        property bool fixtureMode: true
        property bool saveSucceeds: true
        property var schedules: [{days: ["Mon", "Tue", "Wed", "Thu", "Fri"], time: "08:00", limit: 80, rate: -1}]
        property var lastEntries: []
        property bool lastEnabled: false
        property bool scheduleDirty: false
        property bool legacySchedule: false
        property bool serviceStartsAtBoot: true

        // Emitted by FrameworkKcm::save() and load()
        signal scheduleSaveRequested()
        signal scheduleResetRequested()
        signal scheduleSaved()
        signal scheduleChanged()

        // Like FrameworkKcm in fixture mode: success is reported by scheduleSaved()
        function configureSchedule(enabled, entries) {
            lastEnabled = enabled;
            lastEntries = entries;
            if (!saveSucceeds) {
                return false;
            }
            scheduleEnabled = enabled;
            schedules = entries;
            scheduleSaved();
            return true;
        }
    }

    SchedulePage {
        id: schedulePage
        anchors.fill: parent
        backend: mockBackend
    }

    CloseGuard {
        id: closeGuard
    }

    TestCase {
        name: "ScheduleLifecycle"
        when: windowShown

        function activateButton(button) {
            verify(button !== null);
            tryVerify(function() {
                return button.visible && button.enabled && button.width > 0 && button.height > 0;
            });
            button.forceActiveFocus(Qt.TabFocusReason);
            tryVerify(function() { return button.activeFocus; });
            keyClick(Qt.Key_Space);
        }

        function init() {
            mockBackend.scheduleEnabled = true;
            mockBackend.schedules = [{days: ["Mon", "Tue", "Wed", "Thu", "Fri"], time: "08:00", limit: 80, rate: -1}];
            mockBackend.saveSucceeds = true;
            mockBackend.lastEntries = [];
            mockBackend.legacySchedule = false;
            mockBackend.serviceStartsAtBoot = true;
            closeGuard.busy = false;
            closeGuard.dirty = false;
            closeGuard.allowClose = false;
            schedulePage.discardChanges();
        }

        function test_initialLoadIsClean() {
            compare(schedulePage.hasUnsavedChanges, false);
            compare(schedulePage.scheduleEnabled, true);
        }

        function test_productionLocalizationContextIsAvailable() {
            verify(productionI18nContext !== null);
            compare(productionI18nContext.i18n("Localized %1", "text"), "Localized text");
        }

        function test_scheduleHeadingUsesProductionI18nArguments() {
            const heading = findChild(schedulePage, "scheduleHeading0");
            verify(heading !== null);
            compare(heading.text, "Schedule 1");
            verify(heading.text.indexOf("I18N_ARGUMENT_MISSING") < 0);
            verify(heading.text.indexOf("I18N_ARGUMENT_EXCESS") < 0);
        }

        function test_enableToggleAndRevert() {
            const enabledCheckBox = findChild(schedulePage, "scheduleEnabledCheckBox");
            verify(enabledCheckBox !== null);
            tryVerify(function() {
                return enabledCheckBox.visible && enabledCheckBox.enabled
                    && enabledCheckBox.width > 0 && enabledCheckBox.height > 0;
            });
            enabledCheckBox.forceActiveFocus(Qt.TabFocusReason);
            tryVerify(function() { return enabledCheckBox.activeFocus; });

            keyClick(Qt.Key_Space);
            tryCompare(enabledCheckBox, "checked", false);
            compare(schedulePage.scheduleEnabled, false);
            compare(schedulePage.hasUnsavedChanges, true);

            keyClick(Qt.Key_Space);
            tryCompare(enabledCheckBox, "checked", true);
            compare(schedulePage.scheduleEnabled, true);
            compare(schedulePage.hasUnsavedChanges, false);
        }

        function test_editsAndRevertingToSavedSnapshot() {
            schedulePage.toggleDay(0, "Sat", true);
            compare(schedulePage.hasUnsavedChanges, true);
            schedulePage.toggleDay(0, "Sat", false);
            compare(schedulePage.hasUnsavedChanges, false);

            const addButton = findChild(schedulePage, "addScheduleButton");
            verify(addButton !== null);
            activateButton(addButton);
            compare(schedulePage.hasUnsavedChanges, true);
            const removeButton = findChild(schedulePage, "removeScheduleButton1");
            activateButton(removeButton);
            compare(schedulePage.hasUnsavedChanges, false);
        }

        function test_failedSaveKeepsDirtyAndSuccessfulSaveClearsIt() {
            schedulePage.toggleDay(0, "Sat", true);
            const saveButton = findChild(schedulePage, "saveScheduleButton");
            verify(saveButton !== null);
            mockBackend.saveSucceeds = false;
            activateButton(saveButton);
            compare(schedulePage.hasUnsavedChanges, true);
            compare(mockBackend.schedules[0].days.indexOf("Sat"), -1);

            mockBackend.saveSucceeds = true;
            activateButton(saveButton);
            compare(schedulePage.hasUnsavedChanges, false);
            compare(schedulePage.changesSaved, true);
            verify(mockBackend.schedules[0].days.indexOf("Sat") >= 0);
        }

        function test_textEditsAreTrackedBeforeEditingFinishes() {
            const timeField = findChild(schedulePage, "scheduleTimeField0");
            verify(timeField !== null);
            timeField.forceActiveFocus();
            keyClick(Qt.Key_A, Qt.ControlModifier);
            keyClick(Qt.Key_0);
            keyClick(Qt.Key_9);
            keyClick(Qt.Key_Colon);
            keyClick(Qt.Key_3);
            keyClick(Qt.Key_0);
            compare(schedulePage.hasUnsavedChanges, true);
            schedulePage.saveSchedules();
            compare(mockBackend.lastEntries[0].time, "09:30");
            compare(schedulePage.hasUnsavedChanges, false);
        }

        function test_explicitDiscardRestoresSavedSnapshot() {
            schedulePage.toggleDay(0, "Sat", true);
            compare(schedulePage.hasUnsavedChanges, true);
            schedulePage.discardChanges();
            compare(schedulePage.hasUnsavedChanges, false);
            compare(schedulePage.currentSnapshot(), JSON.stringify({
                enabled: true,
                schedules: [{days: ["Mon", "Tue", "Wed", "Thu", "Fri"], time: "08:00", limit: 80, rate: -1}]
            }));
        }

        function test_dirtyStateReachesTheBackend() {
            compare(mockBackend.scheduleDirty, false);
            schedulePage.toggleDay(0, "Sat", true);
            compare(mockBackend.scheduleDirty, true);
            schedulePage.toggleDay(0, "Sat", false);
            compare(mockBackend.scheduleDirty, false);
        }

        function test_applySavesTheSchedule() {
            schedulePage.toggleDay(0, "Sat", true);
            mockBackend.scheduleSaveRequested();
            compare(schedulePage.hasUnsavedChanges, false);
            compare(mockBackend.scheduleDirty, false);
            verify(mockBackend.schedules[0].days.indexOf("Sat") >= 0);
        }

        function test_applyWithoutEditsDoesNotSave() {
            mockBackend.lastEntries = [];
            mockBackend.scheduleSaveRequested();
            compare(mockBackend.lastEntries.length, 0);
        }

        function test_resetDiscardsScheduleEdits() {
            schedulePage.toggleDay(0, "Sat", true);
            mockBackend.scheduleResetRequested();
            compare(schedulePage.hasUnsavedChanges, false);
            compare(mockBackend.scheduleDirty, false);
            compare(schedulePage.entries()[0].days.indexOf("Sat"), -1);
        }

        function test_chargeSpeedIsSavedWithTheEntry() {
            const rateCheck = findChild(schedulePage, "scheduleRateCheck0");
            verify(rateCheck !== null);
            compare(rateCheck.checked, false);
            rateCheck.toggle();
            rateCheck.toggled();
            compare(schedulePage.entries()[0].rate, 0.5);
            compare(schedulePage.hasUnsavedChanges, true);

            // Speed only
            const limitCheck = findChild(schedulePage, "scheduleLimitCheck0");
            limitCheck.toggle();
            limitCheck.toggled();
            compare(schedulePage.entries()[0].limit, -1);

            schedulePage.saveSchedules();
            compare(mockBackend.lastEntries[0].rate, 0.5);
            compare(mockBackend.lastEntries[0].limit, -1);
            compare(schedulePage.hasUnsavedChanges, false);
            compare(findChild(schedulePage, "scheduleRateSpinBox0").displayText, "0.5×");
        }

        function test_scheduleReadLaterReplacesAnUneditedPage() {
            mockBackend.schedules = [{days: ["Sun"], time: "21:00", limit: -1, rate: 0.3}];
            mockBackend.scheduleChanged();
            compare(schedulePage.entries()[0].rate, 0.3);
            compare(schedulePage.hasUnsavedChanges, false);
        }

        function test_scheduleReadLaterKeepsEdits() {
            schedulePage.toggleDay(0, "Sat", true);
            mockBackend.schedules = [{days: ["Sun"], time: "21:00", limit: -1, rate: 0.3}];
            mockBackend.scheduleChanged();
            verify(schedulePage.entries()[0].days.indexOf("Sat") >= 0);
        }

        function test_warnings() {
            const legacy = findChild(schedulePage, "legacyScheduleMessage");
            const boot = findChild(schedulePage, "serviceNotAtBootMessage");
            compare(legacy.visible, false);
            compare(boot.visible, false);
            mockBackend.legacySchedule = true;
            mockBackend.serviceStartsAtBoot = false;
            tryCompare(legacy, "visible", true);
            tryCompare(boot, "visible", true);
            // Only relevant while the schedule is on
            schedulePage.scheduleEnabled = false;
            tryCompare(boot, "visible", false);
        }

        function test_busyBlocksCleanCloseEvenWhenDiscardWasAllowed() {
            closeGuard.dirty = false;
            closeGuard.allowClose = false;
            compare(closeGuard.shouldBlockClose, false);

            closeGuard.busy = true;
            compare(closeGuard.shouldBlockClose, true);
            closeGuard.allowClose = true;
            compare(closeGuard.shouldBlockClose, true);
        }

        function test_busyBlocksDirtyCloseAndWaitsForOperation() {
            closeGuard.dirty = true;
            compare(closeGuard.shouldBlockClose, true);
            closeGuard.busy = true;
            compare(closeGuard.shouldBlockClose, true);
            closeGuard.busy = false;
            compare(closeGuard.shouldBlockClose, true);
            closeGuard.allowClose = true;
            compare(closeGuard.shouldBlockClose, false);
        }
    }
}
