// SPDX-License-Identifier: GPL-3.0-or-later

#include "frameworkkcm.h"

#include <KLocalizedString>
#include <KPluginMetaData>

#include <QDBusConnection>
#include <QDBusContext>
#include <QDBusMetaType>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QSignalSpy>
#include <QStandardPaths>
#include <QtTest>

namespace {
    constexpr auto s_service = "io.github.frameworkkcm.Daemon1";
    constexpr auto s_path = "/io/github/frameworkkcm/Daemon1";
    class FakeDaemon final : public QObject, protected QDBusContext {
        Q_OBJECT
        Q_CLASSINFO("D-Bus Interface", "io.github.frameworkkcm.Daemon1")

    public:
        bool powerAvailable = false;
        int powerCalls = 0;
        bool scheduleEnabled = false;
        QList<QVariantMap> scheduleEntries;
        int scheduleSets = 0;

    public Q_SLOTS:
        QVariantMap GetSystemInfo() const { return {{QStringLiteral("product"), QStringLiteral("Probe Laptop")}}; }

        QVariantMap GetPower() {
            ++powerCalls;
            if (!powerAvailable) {
                sendErrorReply(QDBusError::Failed, QStringLiteral("simulated initial power read failure"));
                return {};
            }
            return {{QStringLiteral("percentage"), 67}};
        }

        QVariantMap GetChargeSettings() const {
            return {{QStringLiteral("maxLimit"), 100},
                    {QStringLiteral("rateLimit"), 1.0},
                    {QStringLiteral("rateLimitSoc"), -1.0},
                    {QStringLiteral("overrideActive"), false}};
        }

        // aa{sv} like frameworkd, not av
        QVariantMap GetChargeSchedule() const {
            return {{QStringLiteral("enabled"), scheduleEnabled},
                    {QStringLiteral("entries"), QVariant::fromValue(scheduleEntries)}};
        }

        // Only callable with the signature frameworkd has: baa{sv}
        void SetChargeSchedule(bool enabled, const QList<QVariantMap> &entries) {
            ++scheduleSets;
            scheduleEnabled = enabled;
            scheduleEntries = entries;
        }

        QVariantMap GetFanControl() const {
            return {{QStringLiteral("mode"), QStringLiteral("auto")}, {QStringLiteral("value"), 0}};
        }

        QVariantMap GetInput() const {
            return {{QStringLiteral("fpLedSupported"), false},
                    {QStringLiteral("fpLedLevel"), QString()},
                    {QStringLiteral("hapticIntensity"), -1},
                    {QStringLiteral("clickForce"), QString()}};
        }
    };
} // namespace

class RetryServiceProbe final : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void initTestCase() {
        KLocalizedString::setApplicationDomain(QByteArrayLiteral("kcm_framework"));
        qDBusRegisterMetaType<QList<QVariantMap>>();
        // Keep the legacy schedule file away from the real configuration
        QStandardPaths::setTestModeEnabled(true);
    }

    static QString legacyScheduleFile() {
        return QStandardPaths::writableLocation(QStandardPaths::ConfigLocation) +
            QStringLiteral("/framework-kcm/schedule.json");
    }

    void scheduleRoundTripsThroughTheDaemon() {
        auto bus = QDBusConnection::systemBus();
        QVERIFY(bus.registerService(QString::fromLatin1(s_service)));
        FakeDaemon daemon;
        daemon.scheduleEnabled = true;
        daemon.scheduleEntries = {{{QStringLiteral("days"), QStringList{QStringLiteral("Sat")}},
                                   {QStringLiteral("time"), QStringLiteral("09:00")},
                                   {QStringLiteral("limit"), 90},
                                   {QStringLiteral("rate"), -1.0}}};
        QVERIFY(bus.registerObject(QString::fromLatin1(s_path), &daemon, QDBusConnection::ExportAllSlots));

        FrameworkKcm settings(nullptr, KPluginMetaData());
        QSignalSpy saved(&settings, &FrameworkKcm::scheduleSaved);
        settings.load();
        QTRY_VERIFY(settings.scheduleEnabled());
        QCOMPARE(settings.schedules().size(), 1);
        const auto loaded = settings.schedules().first().toMap();
        QCOMPARE(loaded.value(QStringLiteral("days")).toStringList(), QStringList{QStringLiteral("Sat")});
        QCOMPARE(loaded.value(QStringLiteral("limit")).toInt(), 90);
        QCOMPARE(loaded.value(QStringLiteral("rate")).toDouble(), -1.0);
        QVERIFY(!settings.legacySchedule());

        // Speed only, slightly off the 0.1 grid
        const QVariantList entries{
            QVariantMap{{QStringLiteral("days"), QStringList{QStringLiteral("Mon"), QStringLiteral("Tue")}},
                        {QStringLiteral("time"), QStringLiteral("22:00")},
                        {QStringLiteral("limit"), -1},
                        {QStringLiteral("rate"), 0.30000000000000004}}};
        QVERIFY(settings.configureSchedule(true, entries));
        QVERIFY(settings.busy());
        QTRY_COMPARE(saved.count(), 1);
        QVERIFY(!settings.busy());
        QCOMPARE(daemon.scheduleSets, 1);
        QVERIFY(daemon.scheduleEnabled);
        QCOMPARE(daemon.scheduleEntries.size(), 1);
        const auto sent = daemon.scheduleEntries.first();
        QCOMPARE(sent.value(QStringLiteral("days")).toStringList(),
                 (QStringList{QStringLiteral("Mon"), QStringLiteral("Tue")}));
        QCOMPARE(sent.value(QStringLiteral("time")).toString(), QStringLiteral("22:00"));
        QCOMPARE(sent.value(QStringLiteral("limit")).toInt(), -1);
        QCOMPARE(sent.value(QStringLiteral("rate")).toDouble(), 0.3);
        QCOMPARE(settings.schedules().first().toMap().value(QStringLiteral("rate")).toDouble(), 0.3);

        bus.unregisterObject(QString::fromLatin1(s_path));
        bus.unregisterService(QString::fromLatin1(s_service));
    }

    void invalidScheduleIsRejectedBeforeSending() {
        auto bus = QDBusConnection::systemBus();
        QVERIFY(bus.registerService(QString::fromLatin1(s_service)));
        FakeDaemon daemon;
        QVERIFY(bus.registerObject(QString::fromLatin1(s_path), &daemon, QDBusConnection::ExportAllSlots));

        FrameworkKcm settings(nullptr, KPluginMetaData());
        const QVariantList neither{QVariantMap{{QStringLiteral("days"), QStringList{QStringLiteral("Mon")}},
                                               {QStringLiteral("time"), QStringLiteral("07:00")},
                                               {QStringLiteral("limit"), -1},
                                               {QStringLiteral("rate"), -1.0}}};
        QVERIFY(!settings.configureSchedule(true, neither));
        QVERIFY(!settings.errorMessage().isEmpty());
        QVERIFY(!settings.busy());
        QTest::qWait(200);
        QCOMPARE(daemon.scheduleSets, 0);

        bus.unregisterObject(QString::fromLatin1(s_path));
        bus.unregisterService(QString::fromLatin1(s_service));
    }

    void legacyScheduleIsOfferedAndRemovedOnSave() {
        const auto path = legacyScheduleFile();
        QVERIFY(QDir().mkpath(QFileInfo(path).absolutePath()));
        QFile file(path);
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.write(R"({"enabled": true, "schedules": [{"days": ["Sun"], "time": "20:00", "limit": 60}]})");
        file.close();

        auto bus = QDBusConnection::systemBus();
        QVERIFY(bus.registerService(QString::fromLatin1(s_service)));
        FakeDaemon daemon;
        QVERIFY(bus.registerObject(QString::fromLatin1(s_path), &daemon, QDBusConnection::ExportAllSlots));

        FrameworkKcm settings(nullptr, KPluginMetaData());
        QSignalSpy saved(&settings, &FrameworkKcm::scheduleSaved);
        settings.load();
        QTRY_VERIFY(settings.legacySchedule());
        QVERIFY(settings.scheduleEnabled());
        const auto legacy = settings.schedules().first().toMap();
        QCOMPARE(legacy.value(QStringLiteral("limit")).toInt(), 60);
        QCOMPARE(legacy.value(QStringLiteral("rate")).toDouble(), -1.0);

        QVERIFY(settings.configureSchedule(true, settings.schedules()));
        QTRY_COMPARE(saved.count(), 1);
        QCOMPARE(daemon.scheduleSets, 1);
        QVERIFY(!settings.legacySchedule());
        QVERIFY(!QFile::exists(path));

        bus.unregisterObject(QString::fromLatin1(s_path));
        bus.unregisterService(QString::fromLatin1(s_service));
    }

    void retryReadsPowerAfterInitialFailure() {
        auto bus = QDBusConnection::systemBus();
        QVERIFY(bus.isConnected());
        QVERIFY(bus.registerService(QString::fromLatin1(s_service)));

        FakeDaemon daemon;
        QVERIFY(bus.registerObject(QString::fromLatin1(s_path), &daemon, QDBusConnection::ExportAllSlots));

        FrameworkKcm settings(nullptr, KPluginMetaData());
        QSignalSpy powerChanged(&settings, &FrameworkKcm::powerChanged);
        QVERIFY(powerChanged.isValid());

        settings.load();
        settings.setChargeLimit(90);
        QTRY_COMPARE(daemon.powerCalls, 1);
        QCOMPARE(settings.powerInfo().value(QStringLiteral("percentage")).toInt(), 0);

        daemon.powerAvailable = true;
        settings.retryService();

        QTRY_COMPARE(settings.powerInfo().value(QStringLiteral("percentage")).toInt(), 67);
        QCOMPARE(daemon.powerCalls, 2);
        QCOMPARE(powerChanged.count(), 1);
        QCOMPARE(settings.chargeLimit(), 90);

        bus.unregisterObject(QString::fromLatin1(s_path));
        bus.unregisterService(QString::fromLatin1(s_service));
    }

    void batteryTabPollsPowerAndOverviewReadsOnce() {
        auto bus = QDBusConnection::systemBus();
        QVERIFY(bus.registerService(QString::fromLatin1(s_service)));
        FakeDaemon daemon;
        daemon.powerAvailable = true;
        QVERIFY(bus.registerObject(QString::fromLatin1(s_path), &daemon, QDBusConnection::ExportAllSlots));

        FrameworkKcm settings(nullptr, KPluginMetaData());
        settings.setLiveData(QStringLiteral("power"));
        QTRY_COMPARE(settings.powerInfo().value(QStringLiteral("percentage")).toInt(), 67);
        // Polled every couple of seconds while the Battery tab is shown
        QTRY_VERIFY_WITH_TIMEOUT(daemon.powerCalls >= 2, 5000);

        // The Overview reads once (unless a poll was still in flight), then stops
        settings.setLiveData(QStringLiteral("overview"));
        const int atSwitch = daemon.powerCalls;
        QTest::qWait(5000);
        QVERIFY(daemon.powerCalls <= atSwitch + 1);

        bus.unregisterObject(QString::fromLatin1(s_path));
        bus.unregisterService(QString::fromLatin1(s_service));
    }

    void scheduleEditsCountTowardsNeedsSave() {
        FrameworkKcm settings(nullptr, KPluginMetaData());
        QSignalSpy saveRequested(&settings, &FrameworkKcm::scheduleSaveRequested);
        QSignalSpy resetRequested(&settings, &FrameworkKcm::scheduleResetRequested);
        QVERIFY(!settings.needsSave());

        settings.setScheduleDirty(true);
        QVERIFY(settings.needsSave());

        // Apply and Reset hand the schedule to the page that holds its edits
        settings.save();
        QCOMPARE(saveRequested.count(), 1);
        settings.load();
        QCOMPARE(resetRequested.count(), 1);
        // The page didn't clear its edits, so they still need saving
        QVERIFY(settings.needsSave());

        settings.setScheduleDirty(false);
        QVERIFY(!settings.needsSave());
    }
};

QTEST_GUILESS_MAIN(RetryServiceProbe)

#include "retry_service_probe.moc"
