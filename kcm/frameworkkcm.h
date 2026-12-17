// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#ifdef FRAMEWORK_STANDALONE
#include <QObject>
#else
#include <KQuickConfigModule>
#endif

#include <QDBusError>
#include <QDBusMessage>
#include <QTimer>
#include <QVariant>

#include <functional>

// Settings the user edits; applied through the daemon on save()
struct FrameworkSettings {
    // Defaults; defaults() and representsDefaults use these (see withDefaults())
    int chargeLimit = 100;
    double chargeRateLimit = 1.0;
    int chargeRateSoc = -1; // -1: limit applies at any battery level
    QString fanMode = QStringLiteral("auto"); // auto, duty, rpm
    int fanDuty = 50;
    int fanRpm = 3000;
    QString fpLedLevel;
    int hapticIntensity = -1; // -1: never set, the touchpad can't report it
    QString clickForce;
    int kbdBacklightTimeout = 0; // seconds without input before the keyboard backlight turns off; 0: never

    bool operator==(const FrameworkSettings &) const = default;
};

#ifdef FRAMEWORK_STANDALONE
class FrameworkKcm : public QObject {

#else
class FrameworkKcm : public KQuickConfigModule {
#endif
    Q_OBJECT

#ifdef FRAMEWORK_STANDALONE
    Q_PROPERTY(bool needsSave READ needsSave NOTIFY needsSaveChanged)
#endif
    Q_PROPERTY(bool daemonAvailable READ daemonAvailable NOTIFY daemonAvailableChanged)
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)
    Q_PROPERTY(QString errorMessage READ errorMessage NOTIFY errorMessageChanged)
    Q_PROPERTY(bool fixtureMode READ fixtureMode CONSTANT)
    Q_PROPERTY(QString fixtureModel READ fixtureModel NOTIFY fixtureChanged)
    Q_PROPERTY(QVariantList fixtureModels READ fixtureModels CONSTANT)
    Q_PROPERTY(bool supportsKeyboardBacklight READ supportsKeyboardBacklight NOTIFY supportChanged)
    Q_PROPERTY(bool supportsInputDeck READ supportsInputDeck NOTIFY fixtureChanged)
    Q_PROPERTY(bool supportsTabletMode READ supportsTabletMode NOTIFY fixtureChanged)
    Q_PROPERTY(bool supportsTouchscreen READ supportsTouchscreen NOTIFY fixtureChanged)
    Q_PROPERTY(QVariantMap powerInfo READ powerInfo NOTIFY powerChanged)
    Q_PROPERTY(bool scheduleEnabled READ scheduleEnabled NOTIFY scheduleChanged)
    Q_PROPERTY(QVariantList schedules READ schedules NOTIFY scheduleChanged)
    // A schedule saved by an earlier version as user systemd timers; it runs
    // nowhere until it's saved to frameworkd
    Q_PROPERTY(bool legacySchedule READ legacySchedule NOTIFY scheduleChanged)
    // False when frameworkd.service is known not to start at boot, so schedules
    // only run once something starts it
    Q_PROPERTY(bool serviceStartsAtBoot READ serviceStartsAtBoot NOTIFY serviceStartsAtBootChanged)
    // Unsaved edits on the schedule page; they count towards needsSave so Apply,
    // Reset and the unsaved-changes prompts cover them too
    Q_PROPERTY(bool scheduleDirty READ scheduleDirty WRITE setScheduleDirty NOTIFY scheduleDirtyChanged)

    // Which live readings the visible page needs: "thermal", "power" or "ports"
    // (polled), "overview" (thermal and power, read once) or empty
    Q_PROPERTY(QString liveData READ liveData WRITE setLiveData NOTIFY liveDataChanged)

    // Live readings, refreshed every couple of seconds while shown
    Q_PROPERTY(QVariantMap systemInfo READ systemInfo NOTIFY systemInfoChanged)
    Q_PROPERTY(QVariantList sensors READ sensors NOTIFY thermalChanged)
    Q_PROPERTY(QVariantList fans READ fans NOTIFY thermalChanged)
    Q_PROPERTY(QVariantMap throttle READ throttle NOTIFY thermalChanged)
    Q_PROPERTY(QVariantList ports READ ports NOTIFY portsChanged)
    Q_PROPERTY(bool fpLedSupported READ fpLedSupported NOTIFY supportChanged)
    Q_PROPERTY(bool chargeLimitOverridden READ chargeLimitOverridden NOTIFY chargeOverrideChanged)

    // Editable settings
    Q_PROPERTY(int chargeLimit READ chargeLimit WRITE setChargeLimit NOTIFY settingsChanged)
    Q_PROPERTY(double chargeRateLimit READ chargeRateLimit WRITE setChargeRateLimit NOTIFY settingsChanged)
    Q_PROPERTY(int chargeRateSoc READ chargeRateSoc WRITE setChargeRateSoc NOTIFY settingsChanged)
    Q_PROPERTY(QString fanMode READ fanMode WRITE setFanMode NOTIFY settingsChanged)
    Q_PROPERTY(int fanDuty READ fanDuty WRITE setFanDuty NOTIFY settingsChanged)
    Q_PROPERTY(int fanRpm READ fanRpm WRITE setFanRpm NOTIFY settingsChanged)
    Q_PROPERTY(QString fpLedLevel READ fpLedLevel WRITE setFpLedLevel NOTIFY settingsChanged)
    Q_PROPERTY(int hapticIntensity READ hapticIntensity WRITE setHapticIntensity NOTIFY settingsChanged)
    Q_PROPERTY(QString clickForce READ clickForce WRITE setClickForce NOTIFY settingsChanged)
    Q_PROPERTY(int kbdBacklightTimeout READ kbdBacklightTimeout WRITE setKbdBacklightTimeout NOTIFY settingsChanged)

public:
#ifdef FRAMEWORK_STANDALONE
    explicit FrameworkKcm(QObject *parent = nullptr);
    [[nodiscard]] bool needsSave() const { return m_needsSave; }
    Q_INVOKABLE void load();
    Q_INVOKABLE void save();
    Q_INVOKABLE void defaults();
#else
    FrameworkKcm(QObject *parent, const KPluginMetaData &data);

    void load() override;

    void save() override;

    void defaults() override;
#endif

    [[nodiscard]] bool daemonAvailable() const { return m_daemonAvailable; }
    [[nodiscard]] bool busy() const { return m_busy || m_scheduleBusy; }
    [[nodiscard]] QString errorMessage() const { return m_errorMessage; }
    [[nodiscard]] bool fixtureMode() const { return m_fixtureMode; }
    [[nodiscard]] QString fixtureModel() const { return m_fixtureModel; }

    [[nodiscard]] QVariantList fixtureModels() const;

    [[nodiscard]] bool supportsKeyboardBacklight() const { return m_supportsKeyboardBacklight; }
    [[nodiscard]] bool supportsInputDeck() const { return m_supportsInputDeck; }
    [[nodiscard]] bool supportsTabletMode() const { return m_supportsTabletMode; }
    [[nodiscard]] bool supportsTouchscreen() const { return m_supportsTouchscreen; }
    [[nodiscard]] QVariantMap powerInfo() const { return m_powerInfo; }
    [[nodiscard]] bool scheduleEnabled() const { return m_scheduleEnabled; }
    [[nodiscard]] QVariantList schedules() const { return m_schedules; }
    [[nodiscard]] bool legacySchedule() const { return m_legacySchedule; }
    [[nodiscard]] bool serviceStartsAtBoot() const { return m_serviceStartsAtBoot; }
    [[nodiscard]] bool scheduleDirty() const { return m_scheduleDirty; }

    void setScheduleDirty(bool dirty);
    [[nodiscard]] QString liveData() const { return m_liveData; }

    void setLiveData(const QString &liveData);

    [[nodiscard]] QVariantMap systemInfo() const { return m_systemInfo; }
    [[nodiscard]] QVariantList sensors() const { return m_sensors; }
    [[nodiscard]] QVariantList fans() const { return m_fans; }
    [[nodiscard]] QVariantMap throttle() const { return m_throttle; }
    [[nodiscard]] QVariantList ports() const { return m_ports; }
    [[nodiscard]] bool fpLedSupported() const { return m_fpLedSupported; }
    [[nodiscard]] bool chargeLimitOverridden() const { return m_chargeLimitOverridden; }

    [[nodiscard]] int chargeLimit() const { return m_current.chargeLimit; }
    [[nodiscard]] double chargeRateLimit() const { return m_current.chargeRateLimit; }
    [[nodiscard]] int chargeRateSoc() const { return m_current.chargeRateSoc; }
    [[nodiscard]] QString fanMode() const { return m_current.fanMode; }
    [[nodiscard]] int fanDuty() const { return m_current.fanDuty; }
    [[nodiscard]] int fanRpm() const { return m_current.fanRpm; }
    [[nodiscard]] QString fpLedLevel() const { return m_current.fpLedLevel; }
    [[nodiscard]] int hapticIntensity() const { return m_current.hapticIntensity; }
    [[nodiscard]] QString clickForce() const { return m_current.clickForce; }
    [[nodiscard]] int kbdBacklightTimeout() const { return m_current.kbdBacklightTimeout; }

    void setChargeLimit(int value);

    void setChargeRateLimit(double value);

    void setChargeRateSoc(int value);

    void setFanMode(const QString &value);

    void setFanDuty(int value);

    void setFanRpm(int value);

    void setFpLedLevel(const QString &value);

    void setHapticIntensity(int value);

    void setClickForce(const QString &value);

    void setKbdBacklightTimeout(int value);

    Q_INVOKABLE void clearError();

    // Re-read everything from frameworkd, keeping unsaved edits
    Q_INVOKABLE void retryService();

    Q_INVOKABLE void setFixtureModel(const QString &model);

    Q_INVOKABLE QString sensorDisplayName(const QString &location, const QString &fallback) const;

    Q_INVOKABLE QString sensorStatusDisplayName(const QString &status) const;

    Q_INVOKABLE QString fanDisplayName(const QString &position, const QString &fallback) const;

    // Checks the entries and sends them to frameworkd. Returns false if they're
    // invalid; scheduleSaved() follows once the daemon has them
    Q_INVOKABLE bool configureSchedule(bool enabled, const QVariantList &schedules);

    // Charge to 100% until the next boot; applied immediately, not on Apply
    Q_INVOKABLE void overrideChargeLimit();

    Q_INVOKABLE void cancelChargeLimitOverride();

Q_SIGNALS:
#ifdef FRAMEWORK_STANDALONE
    void needsSaveChanged();
#endif
    void daemonAvailableChanged();

    void busyChanged();

    void errorMessageChanged();

    void liveDataChanged();

    void systemInfoChanged();

    void thermalChanged();

    void portsChanged();

    void supportChanged();

    void settingsChanged();

    void chargeOverrideChanged();

    void fixtureChanged();

    void powerChanged();

    void scheduleChanged();

    void scheduleDirtyChanged();

    void scheduleSaved();

    void serviceStartsAtBootChanged();

    // Apply and Reset also cover the schedule page, which keeps its own edits
    void scheduleSaveRequested();

    void scheduleResetRequested();

private:
    using ReplyHandler = std::function<void(const QDBusMessage &)>;
    using ErrorHandler = std::function<void(const QDBusError &)>;

    void call(const QString &method, const QVariantList &args, const ReplyHandler &onReply,
              const ErrorHandler &onError = {}, int timeout = -1);

    void readService();

    void readPower(const std::function<void()> &finished);

    [[nodiscard]] bool liveReadsPower() const;

    void refreshLive();

    void loadSettings();

    void loadFixture();

    void readServiceStartsAtBoot();

    // Show a schedule saved by an earlier version; true if there was one
    bool loadLegacySchedule();

    void removeLegacySchedule();

    void updateFixtureProfile();

    template<typename T>
    void syncSetting(T FrameworkSettings::*field, const T &value);

    void runNextWrite();

    void settingsEdited();

    void setError(const QString &message);

    void setWriteError(const QDBusError &error);

    // Re-derive needsSave; KQuickConfigModule::save() clears it before the writes finish
    void updateNeedsSave();

    void runAction(const QString &method);

    void setBusy(bool busy);

    void setScheduleBusy(bool busy);

    void setDaemonAvailable(bool available);

    FrameworkSettings m_current;
    FrameworkSettings m_saved;

    struct PendingWrite {
        QString method;
        QVariantList args;

        bool operator==(const PendingWrite &) const = default;
    };

    static PendingWrite fanWrite(const FrameworkSettings &s);

    QList<PendingWrite> m_writeQueue;

#ifdef FRAMEWORK_STANDALONE
    bool m_needsSave = false;
#endif
    bool m_daemonAvailable = true;
    bool m_busy = false;
    bool m_scheduleBusy = false;
    bool m_fixtureMode = false;
    QString m_fixtureModel;
    bool m_supportsKeyboardBacklight = false;
    bool m_supportsInputDeck = false;
    bool m_supportsTabletMode = false;
    bool m_supportsTouchscreen = false;
    int m_liveInFlight = 0;
    bool m_scheduleDirty = false;
    QString m_errorMessage;
    QString m_liveData;
    QTimer m_liveTimer;

    QVariantMap m_systemInfo;
    QVariantMap m_powerInfo;
    QVariantList m_sensors;
    QVariantList m_fans;
    QVariantMap m_throttle;
    QVariantList m_ports;
    bool m_fpLedSupported = false;
    bool m_chargeLimitOverridden = false;
    bool m_scheduleEnabled = false;
    QVariantList m_schedules;
    bool m_legacySchedule = false;
    bool m_serviceStartsAtBoot = true;
};
