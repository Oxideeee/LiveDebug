#include "livedebug-quick/src/main.rs.h"
#include <QJsonDocument>
#include <QJsonObject>
#include <QGuiApplication>
#include <QClipboard>
#include <QProcess>
#include <QUrl>
#include <QFutureWatcher>
#include <QtConcurrentRun>
#include <QQmlApplicationEngine>
#include <QQuickPaintedItem>
#include <QQuickWindow>
#include <QPainter>
#include <QTimer>
#include <QMouseEvent>
#include <QWheelEvent>
#include <QJSValue>
#include <QSGGeometryNode>
#include <QSGFlatColorMaterial>
#include <QSGVertexColorMaterial>
#include <QVector3D>
#include <algorithm>
#include <cmath>
#include <memory>
#include <vector>

static QString text(const rust::String &s) {
    return QString::fromUtf8(s.data(), s.size());
}

// Geometry is normalized once per analysis result. The parent transform handles
// scrolling, zoom and resizing without touching the samples on the render thread.
class LabCurve : public QQuickItem {
    Q_OBJECT
    using Point = QSGGeometry::Point2D;
    struct Batch {
        QColor color;
        std::vector<Point> vertices;
    };
    std::vector<Batch> batches;
public:
    LabCurve() { setFlag(ItemHasContents); }
    Q_INVOKABLE void load(const QJSValue &graph, double lo, double hi, bool logarithmic,
                          const QVariantList &colors, const QColor &shade) {
        batches.clear();
        update();
        const auto rows = graph.property("rows"), cols = graph.property("cols");
        const int n = rows.property("length").toInt();
        const int count = cols.property("length").toInt();
        if (!n || !count || !(hi > lo)) return;
        const bool mask = graph.property("valid").toBool();
        const double start = rows.property(0).property(0).toNumber();
        const bool log = logarithmic && start > 0;
        auto axis = [log](double x) { return log ? std::log(x) : x; };
        const double origin = axis(start);
        const double span = axis(rows.property(n-1).property(0).toNumber()) - origin;
        std::vector<int> indices;
        std::vector<bool> active(count, false);
        std::vector<Point> last(count);
        batches.resize(count + 1);
        batches[0].color = shade;
        for (int c=0; c<count; ++c) {
            indices.push_back(cols.property(c).toInt());
            batches[c+1].color = colors.value(c).value<QColor>();
            batches[c+1].vertices.reserve(2*n);
        }
        float left = -1;
        for (int i=0; i<n; ++i) {
            const auto row = rows.property(i);
            const float x = (axis(row.property(0).toNumber()) - origin) / (span ? span : 1.);
            if (mask) {
                const bool valid = row.property(4).toBool();
                if (!valid && left < 0) left = x;
                if (left >= 0 && (valid || i == n-1)) {
                    auto &v = batches[0].vertices;
                    v.insert(v.end(), {{left,0},{x,0},{x,1},{left,0},{x,1},{left,1}});
                    left = -1;
                }
            }
            for (int c=0; c<count; ++c) {
                const auto value = row.property(indices[c]);
                if (!value.isNumber() || !std::isfinite(value.toNumber())) {
                    active[c] = false;
                    continue;
                }
                const Point p{x, float((hi-value.toNumber())/(hi-lo))};
                if (active[c]) {
                    auto &v = batches[c+1].vertices;
                    v.push_back(last[c]);
                    v.push_back(p);
                }
                last[c] = p;
                active[c] = true;
            }
        }
    }
    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *) override {
        auto *root = old ? old : new QSGNode;
        auto *child = root->firstChild();
        for (size_t i=0; i<batches.size(); ++i) {
            const auto &batch = batches[i];
            auto *node = static_cast<QSGGeometryNode *>(child);
            if (!node) {
                node = new QSGGeometryNode;
                node->setGeometry(new QSGGeometry(QSGGeometry::defaultAttributes_Point2D(), 0));
                node->setFlag(QSGNode::OwnsGeometry);
                node->setMaterial(new QSGFlatColorMaterial);
                node->setFlag(QSGNode::OwnsMaterial);
                root->appendChildNode(node);
            }
            child = node->nextSibling();
            static_cast<QSGFlatColorMaterial *>(node->material())->setColor(batch.color);
            auto *g = node->geometry();
            g->setDrawingMode(i ? QSGGeometry::DrawLines : QSGGeometry::DrawTriangles);
            const int n = int(batch.vertices.size());
            if (g->vertexCount()!=n) g->allocate(n);
            if (n) std::copy(batch.vertices.begin(), batch.vertices.end(), g->vertexDataAsPoint2D());
            node->markDirty(QSGNode::DirtyGeometry | QSGNode::DirtyMaterial);
        }
        while (child) {
            auto *next = child->nextSibling();
            root->removeChildNode(child);
            delete child;
            child = next;
        }
        return root;
    }
};

class Source : public QObject {
    Q_OBJECT
public:
    explicit Source(Recording &recording) : data(recording) {}
    Recording &data;
    Q_INVOKABLE QString sourcePreview(const QString &path, uint line) const { return text(source_preview(path.toStdString(), line)); }
    Q_INVOKABLE QStringList recent(const QString &action, const QString &path) {
        QStringList result;
        try {
            for (const auto &item : recent_projects(action.toStdString(),path.toStdString()))
                result << text(item);
        } catch (const std::exception &e) {
            emit historyError(QString::fromUtf8(e.what()));
        }
        return result;
    }
    Q_SIGNAL void historyError(const QString &message);
    Q_INVOKABLE QUrl localFile(const QString &path) const { return QUrl::fromLocalFile(path); }
    Q_INVOKABLE QString localPath(const QUrl &url) const { return url.toLocalFile(); }
    using Batch = std::shared_ptr<const MeshBatch>;
    Batch meshes;
    int meshRevision = 0;
    Q_SIGNAL void meshesLoaded(int revision, const QString &json);
    Q_INVOKABLE void reloadMeshes(int revision, const QString &source, const QString &windows) {
        meshRevision = revision;
        meshes.reset();
        auto *watcher = new QFutureWatcher<Batch>(this);
        connect(watcher, &QFutureWatcher<Batch>::finished, this, [this, watcher, revision] {
            if (revision == meshRevision) {
                meshes = watcher->result();
                emit meshesLoaded(revision, text(meshes->metadata));
            }
            watcher->deleteLater();
        });
        watcher->setFuture(QtConcurrent::run([source, windows]() -> Batch {
            return std::make_shared<MeshBatch>(load_meshes(source.toStdString(), windows.toStdString()));
        }));
    }
    Q_SIGNAL void svdLoaded(int requestId, const QString &json);
    Q_INVOKABLE void loadSvd(int requestId, const QString &source, const QString &path) {
        auto *watcher = new QFutureWatcher<QString>(this);
        connect(watcher, &QFutureWatcher<QString>::finished, this, [this, watcher, requestId] {
            emit svdLoaded(requestId, watcher->result());
            watcher->deleteLater();
        });
        watcher->setFuture(QtConcurrent::run([source, path] {
            return text(load_svd(source.toStdString(), path.toStdString()));
        }));
    }
    Q_INVOKABLE QString demoRegisters(double elapsedSeconds) const {
        return text(demo_registers(elapsedSeconds));
    }
    Q_INVOKABLE QString discoverSvds(const QString &source, const QString &deviceHint) const {
        return text(discover_svds(source.toStdString(), deviceHint.toStdString()));
    }
    Q_INVOKABLE QString elfSignature(const QString &source, const QString &elfRaw) const {
        return text(elf_signature(source.toStdString(), elfRaw.toStdString()));
    }
    Q_INVOKABLE QString reloadSymbols(const QString &snapshot) const {
        try {
            return text(reload_symbols(snapshot.toStdString()));
        } catch (const std::exception &e) {
            return QStringLiteral("{\"error\":\"") + QString::fromUtf8(e.what()) + QStringLiteral("\"}");
        }
    }
    Q_INVOKABLE QString readDemoMemory(double baseAddr, int pageSize, int unitBytes, double elapsedSeconds, const QString &prevHex) const {
        return text(read_demo_memory(quint32(baseAddr), quint32(pageSize), quint32(unitBytes), elapsedSeconds, prevHex.toStdString()));
    }
    Q_INVOKABLE QString exportMemory(const QUrl &url, double baseAddr, const QString &rawHex, int unitBytes) const {
        try {
            return text(export_memory(url.toLocalFile().toStdString(), quint32(baseAddr), rawHex.toStdString(), quint32(unitBytes)));
        } catch (const std::exception &e) {
            return QStringLiteral("导出失败 · ") + QString::fromUtf8(e.what());
        }
    }
    Q_INVOKABLE QString diagnoseFault(const QString &source, const QString &elfRaw, const QString &device, const QString &scenario) const {
        return text(diagnose_demo(source.toStdString(), elfRaw.toStdString(), device.toStdString(), scenario.toStdString()));
    }
    Q_INVOKABLE QString diagnoseLiveFault(const QString &source, const QString &elfRaw, const QString &device, const QString &scenario, bool allowHalt) const {
        return text(data.diagnose_live_fault(source.toStdString(), elfRaw.toStdString(), device.toStdString(), scenario.toStdString(), allowHalt));
    }
    Q_INVOKABLE void configureSessions(bool enabled, double gb, uint days, const QString &label) {
        data.configure_sessions(enabled, gb, days, label.toStdString());
    }
    Q_INVOKABLE QString sessionWarning() { return text(data.session_warning()); }
    Q_INVOKABLE QString analyzeLab(const QString &request, QJSValue callback) {
        try {
            auto job = data.lab_job(request.toStdString());
            auto *watcher = new QFutureWatcher<QString>(this);
            connect(watcher, &QFutureWatcher<QString>::finished, this, [watcher, callback]() mutable {
                if (callback.isCallable()) callback.call({QJSValue(watcher->result())});
                watcher->deleteLater();
            });
            watcher->setFuture(QtConcurrent::run([job=std::move(job)] { return text(job->lab_result()); }));
            return {};
        } catch (const std::exception &e) { return QString::fromUtf8(e.what()); }
    }
    Q_INVOKABLE void editorTrial(const QString &request, QJSValue callback) {
        auto *watcher = new QFutureWatcher<QString>(this);
        connect(watcher, &QFutureWatcher<QString>::finished, this, [watcher, callback]() mutable {
            if (callback.isCallable()) callback.call({QJSValue(watcher->result())});
            watcher->deleteLater();
        });
        watcher->setFuture(QtConcurrent::run([request] {
            return text(editor_trial(request.toStdString()));
        }));
    }
    Q_INVOKABLE void sessionRequest(const QString &request, QJSValue callback) {
        auto *watcher = new QFutureWatcher<QString>(this);
        connect(watcher, &QFutureWatcher<QString>::finished, this, [watcher, callback]() mutable {
            if (callback.isCallable()) callback.call({QJSValue(watcher->result())});
            watcher->deleteLater();
        });
        watcher->setFuture(QtConcurrent::run([request] {
            return text(session_request(request.toStdString()));
        }));
    }
    Q_INVOKABLE bool replayCache(const QString &path, const QString &analysis) {
        QProcess replay;
        auto env = QProcessEnvironment::systemEnvironment();
        env.insert("LIVEDEBUG_CACHE_ANALYSIS", analysis);
        replay.setProcessEnvironment(env);
        replay.setProgram(QCoreApplication::applicationFilePath());
        replay.setArguments({"--cache-view",path});
        return replay.startDetached();
    }
    Q_INVOKABLE void discoverProbes(QJSValue callback) {
        auto *watcher = new QFutureWatcher<QString>(this);
        connect(watcher, &QFutureWatcher<QString>::finished, this, [watcher, callback]() mutable {
            if (callback.isCallable()) callback.call({QJSValue(watcher->result())});
            watcher->deleteLater();
        });
        watcher->setFuture(QtConcurrent::run([] {
            return text(discover_probes());
        }));
    }
    Q_INVOKABLE QString appVersionInfo() const {
        return text(version_summary_json());
    }
    Q_INVOKABLE QString startUpdateCheck(bool manual, const QString &skippedVersion) const {
        return text(start_update_check(manual, skippedVersion.toStdString()));
    }
    Q_INVOKABLE QString pollUpdateCheck() const { return text(poll_update_check()); }
    Q_INVOKABLE QString startUpdateApply() const { return text(start_update_apply()); }
    Q_INVOKABLE QString pollUpdateApply() const { return text(poll_update_apply()); }
    Q_INVOKABLE QString loadUiConfig() const {
        return text(load_ui_config());
    }
    Q_INVOKABLE QString homeDir() const { return text(home_dir()); }
    Q_INVOKABLE QString cwdDir() const { return text(cwd_dir()); }
    Q_INVOKABLE QString listDirectory(const QString &dirPath, const QString &extsCsv) const {
        return text(list_directory_json(dirPath.toStdString(), extsCsv.toStdString()));
    }
    Q_INVOKABLE QString createDir(const QString &path) const {
        try {
            return text(create_directory(path.toStdString()));
        } catch (const std::exception &e) {
            return QStringLiteral("ERROR:") + QString::fromUtf8(e.what());
        }
    }
    Q_INVOKABLE bool hssActive() const { return data.hss_active(); }
    Q_INVOKABLE void setPreferHss(bool prefer) { data.set_prefer_hss(prefer); }
    Q_INVOKABLE int swdBlocks() const { return int(data.swd_blocks()); }
    Q_INVOKABLE QString readRawHex(double addr, int len) const {
        return text(data.read_raw_hex(quint32(addr), quint32(qMax(1, len))));
    }
    Q_INVOKABLE QString saveUiConfig(const QString &patchJson) const {
        try {
            return text(save_ui_config(patchJson.toStdString()));
        } catch (const std::exception &e) {
            return QStringLiteral("{\"ok\":false,\"error\":\"") + QString::fromUtf8(e.what()) + QStringLiteral("\"}");
        }
    }
    Q_INVOKABLE QString resetUiConfig() const {
        try {
            return text(reset_ui_config());
        } catch (const std::exception &e) {
            return QStringLiteral("{\"ok\":false,\"error\":\"") + QString::fromUtf8(e.what()) + QStringLiteral("\"}");
        }
    }
    Q_INVOKABLE QString importTheme(const QString &path) const {
        try {
            return text(import_theme(path.toStdString()));
        } catch (const std::exception &e) {
            return QStringLiteral("ERROR:") + QString::fromUtf8(e.what());
        }
    }
    Q_INVOKABLE QString saveTextFile(const QString &path, const QString &content) const {
        try {
            return text(save_text_file(path.toStdString(), content.toStdString()));
        } catch (const std::exception &e) {
            return QStringLiteral("ERROR:") + QString::fromUtf8(e.what());
        }
    }
    Q_INVOKABLE QString guiBridgePoll() { return text(gui_bridge_poll(data)); }
    Q_INVOKABLE void guiBridgeReply(const QString &ctx) { gui_bridge_reply(data, ctx.toStdString()); }
    Q_INVOKABLE QString guiBridgeStart(int port, bool allowWrite) const {
        return text(gui_bridge_start(data, quint16(qBound(1024, port, 65535)), allowWrite));
    }
    Q_INVOKABLE QString guiBridgeStop() const { return text(gui_bridge_stop(data)); }
    Q_INVOKABLE QString guiBridgeStatus() const { return text(gui_bridge_status()); }
    Q_INVOKABLE QString guiBridgeSetWrite(bool allowWrite) const { return text(gui_bridge_set_write(data, allowWrite)); }
    Q_INVOKABLE QString guiBridgeExperiment(const QString &request) { return text(gui_bridge_experiment(data, request.toStdString())); }
    Q_INVOKABLE QString guiBridgeInjectShadow() const { return text(gui_bridge_inject_shadow(data)); }
    Q_INVOKABLE QString guiBridgeEmergencyStop() const { return text(gui_bridge_emergency_stop(data)); }
    Q_INVOKABLE QString loadProjectInPlace(const QString &path) const {
        try {
            return text(load_project_json(path.toStdString()));
        } catch (const std::exception &e) {
            return QStringLiteral("{\"error\":\"") + QString::fromUtf8(e.what()) + QStringLiteral("\"}");
        }
    }
    Q_INVOKABLE QVariantMap connectInPlace(const QString &mode, const QString &projectJson, int speedKhz, double pollMs, bool adaptivePace, bool autoRun) {
        QVariantMap res;
        try {
            QStringList ch;
            for (const auto &s : data.connect_in_place(mode.toStdString(), projectJson.toStdString(), quint32(speedKhz), pollMs, adaptivePace, autoRun))
                ch << text(s);
            res["ok"] = true;
            res["channels"] = ch;
        } catch (const std::exception &e) {
            res["ok"] = false;
            res["error"] = QString::fromUtf8(e.what());
        }
        return res;
    }
    Q_INVOKABLE QString inspectTarget(const QString &source, const QString &elf) {
        try {
            data.inspect_target(source.toStdString(), elf.toStdString());
            return {};
        } catch (const std::exception &e) {
            return QString::fromUtf8(e.what());
        }
    }
    Q_INVOKABLE QString takeInspection() { return text(data.take_inspection()); }
    Q_INVOKABLE void disconnectInPlace() { data.disconnect_from_ui(); }
    Q_INVOKABLE QString finishDisconnect() { return text(data.finish_disconnect()); }
    Q_INVOKABLE void setLivePace(double pollMs, bool adaptivePace) { data.set_live_pace(pollMs, adaptivePace); }
    Q_INVOKABLE void setRetention(double exactCacheSecs, bool archiveCompress) { data.set_retention(exactCacheSecs, archiveCompress); }
    Q_INVOKABLE QVariantMap updateLiveWatches(const QString &projectJson) {
        QVariantMap res;
        try {
            QStringList ch;
            for (const auto &s : data.update_live_watches(projectJson.toStdString()))
                ch << text(s);
            res["ok"] = true;
            res["channels"] = ch;
        } catch (const std::exception &e) {
            res["ok"] = false;
            res["error"] = QString::fromUtf8(e.what());
        }
        return res;
    }
    Q_INVOKABLE void clearSamples() { data.clear_samples(); }
    Q_INVOKABLE QString writeSvdRegister(double addr, double value, double bits) const {
        const auto valid = [](double n) {
            return std::isfinite(n) && n >= 0 && n <= 4294967295.0 && std::trunc(n) == n;
        };
        if (!valid(addr) || !valid(value) || !valid(bits))
            return QStringLiteral("寄存器地址、值和位宽必须是无符号 32 位整数");
        try {
            data.write_svd_register(quint32(addr), quint32(value), quint32(bits));
            return {};
        } catch (const std::exception &e) {
            return QString::fromUtf8(e.what());
        }
    }
    Q_INVOKABLE QString writeMemoryBytes(double addr, const QString &hexBytes) const {
        try {
            data.write_memory_bytes(quint32(addr), hexBytes.toStdString());
            return {};
        } catch (const std::exception &e) {
            return QString::fromUtf8(e.what());
        }
    }
    // locate, poll and send enqueue work. "take" only checks the result queue.
    Q_INVOKABLE QString rttRequest(const QString &client, const QString &request) {
        return text(data.rtt_request(client.toStdString(), request.toStdString()));
    }
    Q_INVOKABLE QString exportRttLog(const QString &path, const QString &log) const {
        try {
            export_rtt_log(path.toStdString(), log.toStdString());
            return QStringLiteral("日志已导出 · ") + path;
        } catch (const std::exception &e) {
            return QStringLiteral("导出失败 · ") + QString::fromUtf8(e.what());
        }
    }
    Q_INVOKABLE QString samplingQuality() const { return text(data.sampling_quality()); }
    Q_INVOKABLE QString historySummary() const { return text(data.history_summary()); }
    Q_INVOKABLE QString historySlice(int offset, int limit) const { return text(data.history_slice(size_t(qMax(0, offset)), size_t(qMax(1, limit)))); }
    Q_INVOKABLE QString exportHistoryCsv(const QUrl &url) const {
        try {
            const auto rows = data.export_history_csv(url.toLocalFile().toStdString());
            return QStringLiteral("已导出 %1 行 -> %2").arg(qulonglong(rows)).arg(url.toLocalFile());
        } catch (const std::exception &e) {
            return QStringLiteral("导出失败 · ") + QString::fromUtf8(e.what());
        }
    }
    Q_SIGNAL void historyCsvFinished(const QString &message);
    Q_INVOKABLE void exportHistoryCsvOpts(const QUrl &url, const QString &mode, int decimals) {
        exportSnapshot(data.history_snapshot(),url,mode,decimals);
    }
    Q_INVOKABLE void exportTrigger(const QUrl &url, double zero) {
        try { exportSnapshot(data.trigger_snapshot(zero),url,"raw",15); }
        catch (const std::exception &e) { emit historyCsvFinished(QString::fromUtf8(e.what())); }
    }
    void exportSnapshot(rust::Box<Recording> samples, const QUrl &url, const QString &mode, int decimals) {
        auto *watcher = new QFutureWatcher<QString>(this);
        connect(watcher, &QFutureWatcher<QString>::finished, this, [this, watcher] {
            emit historyCsvFinished(watcher->result());
            watcher->deleteLater();
        });
        watcher->setFuture(QtConcurrent::run([snapshot = std::move(samples), path = url.toLocalFile(), mode, decimals] {
            try {
                const auto rows = snapshot->export_history_csv_with_options(
                    path.toStdString(), mode.toStdString(), quint32(qBound(3, decimals, 15)));
                const auto note = snapshot->archive_end() > 0
                    ? QStringLiteral("（压缩历史使用归档代表值）") : QString();
                return QStringLiteral("已导出 %1 行%2 -> %3").arg(qulonglong(rows)).arg(note, path);
            } catch (const std::exception &e) {
                return QStringLiteral("导出失败 · ") + QString::fromUtf8(e.what());
            }
        }));
    }
    Q_INVOKABLE QString probeStartup() const { return text(data.probe_startup()); }
    Q_INVOKABLE bool isHardware() const { return data.is_hardware(); }
    Q_INVOKABLE bool isPaused() const { return data.paused(); }
    Q_INVOKABLE QString setPaused(bool paused) {
        try {
            data.set_paused(paused);
            return {};
        } catch (const std::exception &e) {
            return QString::fromUtf8(e.what());
        }
    }
    Q_INVOKABLE QString resetTarget(bool halt) {
        try {
            data.reset_target(halt);
            return {};
        } catch (const std::exception &e) {
            return QString::fromUtf8(e.what());
        }
    }
    Q_INVOKABLE QString readSvdRegisters(const QString &addrsJson) const {
        return text(data.read_svd_registers(addrsJson.toStdString()));
    }
    Q_INVOKABLE QString readMemoryPage(double baseAddr, int pageSize, int unitBytes, const QString &prevHex) const {
        return text(data.read_memory_page(quint32(baseAddr), quint32(pageSize), quint32(unitBytes), prevHex.toStdString()));
    }
    Q_INVOKABLE QString writeVariable(double addr, const QString &dtype, int bitOffset, int bitSize, const QString &valueText) const {
        try {
            data.write_variable(quint32(addr), dtype.toStdString(), quint8(bitOffset), quint8(bitSize), valueText.toStdString());
            return {};
        } catch (const std::exception &e) {
            return QString::fromUtf8(e.what());
        }
    }
    Q_SIGNAL void openFinished(const QString &error);
    Q_INVOKABLE void launchSession(const QString &snapshot, const QString &edits, const QString &mode) {
        const bool smoke = property("smokeOpen").toBool();
        auto *watcher = new QFutureWatcher<QString>(this);
        connect(watcher, &QFutureWatcher<QString>::finished, this, [this, watcher] {
            emit openFinished(watcher->result());
            watcher->deleteLater();
        });
        watcher->setFuture(QtConcurrent::run([snapshot, edits, mode, smoke]() -> QString {
            try {
                launch_session(snapshot.toStdString(), edits.toStdString(), mode.toStdString(), smoke);
                return {};
            } catch (const std::exception &e) {
                return QString::fromUtf8(e.what());
            }
        }));
    }
    Q_INVOKABLE void openProject(const QUrl &url) {
        const QString path = url.toLocalFile();
        auto *watcher = new QFutureWatcher<QString>(this);
        connect(watcher, &QFutureWatcher<QString>::finished, this, [this, watcher, path] {
            QString error = watcher->result();
            watcher->deleteLater();
            if (error.isEmpty()) {
                QProcess child;
                child.setProgram(QCoreApplication::applicationFilePath());
                QStringList args{path};
                if (property("smokeOpen").toBool()) {
                    auto env = QProcessEnvironment::systemEnvironment();
                    env.remove("LIVEDEBUG_SMOKE_OPEN");
                    env.remove("LIVEDEBUG_SMOKE_MONITOR");
                    child.setProcessEnvironment(env);
                    args.prepend("--smoke");
                }
                child.setArguments(args);
                if (!child.startDetached()) error = child.errorString();
            }
            emit openFinished(error);
        });
        watcher->setFuture(QtConcurrent::run([path]() -> QString {
            try {
                validate_project(path.toStdString());
                return {};
            } catch (const std::exception &e) {
                return QString::fromUtf8(e.what());
            }
        }));
    }
    Q_INVOKABLE QString capturePath() const { return text(data.capture_path()); }
    Q_INVOKABLE double captureRows() const { return double(data.capture_rows()); }
    Q_INVOKABLE QString beginCapture(const QUrl &url) {
        const auto path = url.toLocalFile();
        if (!path.endsWith(".csv", Qt::CaseInsensitive)) return QStringLiteral("请选择本地 CSV 文件");
        try {
            data.record(path.toStdString());
            return {};
        } catch (const std::exception &e) {
            return QStringLiteral("录制失败 · ") + QString::fromUtf8(e.what());
        }
    }
    Q_INVOKABLE QString endCapture() {
        try {
            data.end_capture();
            return {};
        } catch (const std::exception &e) {
            return QStringLiteral("写入失败 · ") + QString::fromUtf8(e.what());
        }
    }
    Q_INVOKABLE QString validateScope(const QString &config, const QString &sources) const {
        try { data.validate_scope(config.toStdString(),sources.toStdString()); return {}; }
        catch (const std::exception &e) { return QString::fromUtf8(e.what()); }
    }
    Q_INVOKABLE QString operations(uint limit) { return text(data.operations(limit)); }
    Q_INVOKABLE QString blackboxCommand(const QString &s) { return text(data.blackbox_command(s.toStdString())); }
    Q_INVOKABLE QString tune(const QString &request) { return text(data.tune(request.toStdString())); }
    Q_INVOKABLE QString response(const QString &request) const { return text(data.response(request.toStdString())); }
    Q_INVOKABLE QString configureScope(const QString &config, const QString &sources) {
        try { data.configure_scope(config.toStdString(),sources.toStdString()); return {}; }
        catch (const std::exception &e) { return QString::fromUtf8(e.what()); }
    }
    Q_INVOKABLE QStringList scopeSources() const {
        QStringList names;
        for (const auto &n : data.scope_sources()) names << text(n);
        return names;
    }
    Q_INVOKABLE QString scopeState(const QString &command) { return text(data.scope_state(command.toStdString())); }
    Q_INVOKABLE QString previewStats(const QString &config, const QString &name) const {
        try { return text(data.preview_stats(config.toStdString(),name.toStdString())); }
        catch (const std::exception &e) {
            return QString::fromUtf8(QJsonDocument(QJsonObject{{"error",QString::fromUtf8(e.what())}}).toJson(QJsonDocument::Compact));
        }
    }
    Q_INVOKABLE QString previewScope(const QString &config, const QString &name) const {
        try { return text(data.preview_scope(config.toStdString(),name.toStdString())); }
        catch (const std::exception &e) { return QString::fromUtf8(e.what()); }
    }
    Q_INVOKABLE QString pump() { return text(data.pump()); }
    Q_INVOKABLE void run(bool enabled) { data.run(enabled); }
    Q_INVOKABLE QVariantList rotation(const QString &mode, const QVariantList &values) const {
        std::vector<double> input;
        for (const auto &value : values) input.push_back(value.toDouble());
        QVariantList result;
        for (double x : transform(mode.toStdString(), rust::Slice<const double>(input.data(), input.size())))
            result.append(x);
        return result;
    }
    Q_INVOKABLE QVariantList trailPath(int x, int y, int z, double from, double to, double scale, int objects) const {
        const std::int32_t axes[] = {x, y, z};
        const auto path = data.trail_path(rust::Slice<const std::int32_t>(axes, 3), from, to, scale, objects);
        QVariantList result;
        result.reserve(path.size());
        for (double value : path) result.append(value);
        return result;
    }
    Q_INVOKABLE void retainTrail(double seconds) { data.retain_trail(seconds); }
    Q_INVOKABLE double intersection(int channel, double t, const QString &style) const {
        return data.intersection(channel,t,style.toStdString());
    }
    Q_INVOKABLE QString xy(const QString &request) const { return text(data.xy(request.toStdString())); }
    Q_INVOKABLE QString spectra(double a, double b, const QString &request) const { return text(data.spectra(a,b,request.toStdString())); }
    Q_INVOKABLE QString fitInterval(int channel, double a, double b, const QString &request) const { return text(data.fit_interval(channel,a,b,request.toStdString())); }
    Q_INVOKABLE QVariantList interval(int channel, double a, double b, const QString &style) const {
        QVariantList result;
        for (double x : data.interval(channel,a,b,style.toStdString())) result.append(x);
        return result;
    }
    Q_INVOKABLE void copyTable(const QString &table) { QGuiApplication::clipboard()->setText(table); }
    Q_INVOKABLE double at(int i, double f) const { return data.at(i,f); }
    Q_INVOKABLE bool isLive() const { return data.live(); }
    Q_INVOKABLE QStringList magnitudeNames() const {
        QStringList names;
        for (const auto &name : data.magnitude_names()) names << text(name);
        return names;
    }
    Q_INVOKABLE QVariantList bounds(int channel, double zoom, double pan, bool global) const {
        QVariantList result;
        for (double v : data.bounds(channel, zoom, pan, global)) result.append(v);
        return result;
    }
    Q_INVOKABLE double rate() const { return data.rate(); }
    Q_INVOKABLE double archiveEnd() const { return data.archive_end(); }
    Q_INVOKABLE double start() const { return data.start_time(); }
    Q_INVOKABLE double duration() const { return data.duration(); }
};

// As with Wave, QQuickPaintedItem supplies only the software adaptation.
// RHI backends consume one native vertex buffer; no graphics context is borrowed.
class PoseGeometry : public QQuickPaintedItem {
    Q_OBJECT
    using V = QVector3D;
    using Vertex = QSGGeometry::ColoredPoint2D;
    struct Body {
        V origin, x, y, z, light, eye;
        float axis;
        QRgb color;
        bool wire, custom;
        QString model;
        size_t first, count;
        V project(V p) const { return origin + x*p.x() + y*p.y() + z*p.z(); }
    };
    struct Triangle {
        float depth;
        Vertex v[3];
    };
    Source::Batch batch;
    std::vector<Body> bodies;
    std::vector<Triangle> surfaces;
    std::vector<Vertex> edges;
    static Vertex vertex(V p, QRgb c) {
        Vertex v;
        v.set(p.x(), p.y(), qRed(c), qGreen(c), qBlue(c), 255);
        return v;
    }
    static QRgb shade(QRgb c, float f, float spec = 0) {
        auto channel = [=](int x) { return qBound(0, int(x*f + spec*255), 255); };
        return qRgb(channel(qRed(c)), channel(qGreen(c)), channel(qBlue(c)));
    }
    void line(V a, V b, QRgb color, float width = 1) {
        V d(a.y()-b.y(), b.x()-a.x(), 0);
        if (d.lengthSquared() < 1e-8f) return;
        d *= (0.5f*width/d.length());
        auto p = vertex(a+d,color), q = vertex(a-d,color);
        auto r = vertex(b+d,color), s = vertex(b-d,color);
        edges.insert(edges.end(), {p,q,r,r,q,s});
    }
    void triangle(V a, V b, V c, QRgb ca, QRgb cb, QRgb cc) {
        float depth = a.z()+b.z()+c.z();
        if (std::isfinite(depth))
            surfaces.push_back({depth,{vertex(a,ca),vertex(b,cb),vertex(c,cc)}});
    }
    void flat(const Body &o, V a, V b, V c, V n, QRgb color) {
        a=o.project(a); b=o.project(b); c=o.project(c);
        if (o.wire) {
            line(a,b,color); line(b,c,color); line(c,a,color);
        } else {
            auto lit = shade(color, 0.55f+0.45f*std::abs(V::dotProduct(n,o.light)));
            triangle(a,b,c,lit,lit,lit);
        }
    }
    void cube(const Body &o) {
        for (int i=0; i<3; ++i) for (float sign : {-1.f,1.f}) {
            V n,u,v;
            n[i]=sign; u[(i+1)%3]=1; v[(i+2)%3]=1;
            if (!o.wire && V::dotProduct(n,o.eye)<0) continue;
            V a=(n-u-v)*0.5f, b=a+u, c=b+v, d=a+v;
            if (!o.wire) {
                flat(o,a,b,c,n,o.color);
                flat(o,a,c,d,n,o.color);
            }
            auto edge = o.wire ? o.color : shade(o.color,0.45f);
            line(o.project(a),o.project(b),edge);
            line(o.project(b),o.project(c),edge);
            line(o.project(c),o.project(d),edge);
            line(o.project(d),o.project(a),edge);
        }
    }
    void sphere(const Body &o) {
        constexpr int rows=24, cols=48;
        static const auto normals=[] {
            std::array<V,(rows+1)*cols> grid;
            for (int i=0;i<=rows;++i) for (int j=0;j<cols;++j) {
                float a=(float(i)/rows-0.5f)*3.14159265f, b=j*6.28318531f/cols;
                grid[i*cols+j]=V(std::cos(a)*std::cos(b),std::cos(a)*std::sin(b),std::sin(a));
            }
            return grid;
        }();
        const V h1=(o.eye+o.light).normalized(), h2=(o.eye-o.light).normalized();
        struct Sample { V p; QRgb color; float facing; };
        std::array<Sample,(rows+1)*cols> samples;
        for (size_t i=0;i<samples.size();++i) {
            V n=normals[i];
            float facing=V::dotProduct(n,o.eye), l=V::dotProduct(n,o.light);
            float diff=0.36f+0.16f*facing+0.48f*qMax(0.f,l)+0.44f*qMax(0.f,-l);
            auto highlight=[&](V h){return std::pow(qMax(0.f,V::dotProduct(n,h)),28.f);};
            float spec=o.wire ? 0 : 0.42f*highlight(h1)+0.36f*highlight(h2);
            samples[i]={o.project(n*0.5f),shade(o.color,diff,spec),facing};
        }
        for (int i=0;i<rows;++i) for (int j=0;j<cols;++j) {
            int k=i*cols+j, t=i*cols+(j+1)%cols;
            auto a=samples[k], b=samples[t], c=samples[t+cols], d=samples[k+cols];
            if (!o.wire && a.facing+b.facing+c.facing+d.facing>=0) {
                triangle(a.p,b.p,c.p,a.color,b.color,c.color);
                triangle(a.p,c.p,d.p,a.color,c.color,d.color);
            }
            auto seam=[&](Sample p,Sample q) {
                bool front=p.facing+q.facing>=0;
                if (front || o.wire)
                    line(p.p,q.p,shade(o.color,front ? 1.1f : 0.45f),o.wire ? 1.f : 0.75f);
            };
            if (o.wire ? i%4==0 : i==rows/2) seam(a,b);
            if (j%(o.wire ? 4 : cols/4)==0) seam(a,d);
        }
    }
    void build() {
        surfaces.clear(); edges.clear();
        for (const auto &o : bodies) {
            if (o.model==QStringLiteral("球")) sphere(o);
            else if (o.model==QStringLiteral("文件")) {
                if (!batch || o.first>batch->faces.size() || o.count>batch->faces.size()-o.first) continue;
                // Match the Python projected-area test, keeping single-sided
                // sheets visible when all their normals face away.
                auto normal=[](const MeshFace &f){return V(f.normal[0],f.normal[1],f.normal[2]);};
                bool cull=false;
                for (size_t i=o.first;!o.wire && i<o.first+o.count;++i) {
                    if (V::dotProduct(normal(batch->faces[i]),o.eye)>0) { cull=true; break; }
                }
                for (size_t i=o.first;i<o.first+o.count;++i) {
                    const auto &f=batch->faces[i];
                    if (cull && V::dotProduct(normal(f),o.eye)<=0) continue;
                    auto p=[&](int k){return V(f.vertices[k],f.vertices[k+1],f.vertices[k+2]);};
                    const auto &c=f.rgba;
                    auto color=!o.custom && c[3] ? qRgb(c[0],c[1],c[2]) : o.color;
                    flat(o,p(0),p(3),p(6),normal(f),color);
                }
            } else if (o.model!=QStringLiteral("无")) cube(o);
        }
        std::sort(surfaces.begin(),surfaces.end(),[](const auto &a,const auto &b){return a.depth>b.depth;});
        for (const auto &o : bodies) {
            line(o.origin,o.origin+o.x*o.axis,0xffef4444,2.2f);
            line(o.origin,o.origin+o.y*o.axis,0xff22c55e,2.2f);
            line(o.origin,o.origin+o.z*o.axis,0xff38bdf8,2.2f);
        }
    }
public:
    Q_INVOKABLE void beginFrame(QObject *source, int revision) {
        auto *s=qobject_cast<Source *>(source);
        batch=s && s->meshRevision==revision ? s->meshes : nullptr;
        bodies.clear();
        update();
    }
    Q_INVOKABLE void addBody(const QString &model, QColor color, bool custom, bool wire,
                             int first, int count, float axis, const QVariantList &basis) {
        if (basis.size()!=15 || first<0 || count<0) return;
        auto vec=[&](int k){return V(basis[k].toFloat(),basis[k+1].toFloat(),basis[k+2].toFloat());};
        V p=vec(0), x=vec(3)-p, y=vec(6)-p, z=vec(9)-p;
        bodies.push_back({p,x,y,z,vec(12).normalized(),-V(x.z(),y.z(),z.z()).normalized(),
                          axis,color.rgb(),wire,custom,model,size_t(first),size_t(count)});
    }
    void paint(QPainter *p) override {
        p->setPen(Qt::NoPen);
        auto draw=[&](const Vertex *v) {
            QPointF pts[3];
            for (int i=0;i<3;++i) pts[i]=QPointF(v[i].x,v[i].y);
            p->setBrush(QColor(v->r,v->g,v->b));
            p->drawConvexPolygon(pts,3);
        };
        for (const auto &t : surfaces) draw(t.v);
        for (size_t i=0;i<edges.size();i+=3) draw(&edges[i]);
    }
protected:
    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *d) override {
        build();
        if (window()->rendererInterface()->graphicsApi()==QSGRendererInterface::Software)
            return QQuickPaintedItem::updatePaintNode(old,d);
        const size_t surfaceVertices=surfaces.size()*3;
        const size_t totalVertices=surfaceVertices+edges.size();
        if (!totalVertices) { delete old; return nullptr; }

        // Keep triangles intact and below the batch renderer's 16-bit index limit.
        constexpr size_t chunkSize=60000;
        if (old && old->type()!=QSGNode::BasicNodeType) { delete old; old=nullptr; }
        auto *root=old ? old : new QSGNode;
        auto *child=root->firstChild();
        for (size_t start=0;start<totalVertices;start+=chunkSize) {
            const size_t end=std::min(start+chunkSize,totalVertices);
            const int count=int(end-start);
            QSGGeometryNode *node;
            if (child) {
                node=static_cast<QSGGeometryNode *>(child);
                child=child->nextSibling();
            } else {
                node=new QSGGeometryNode;
                auto *g=new QSGGeometry(QSGGeometry::defaultAttributes_ColoredPoint2D(),count);
                g->setDrawingMode(QSGGeometry::DrawTriangles);
                g->setVertexDataPattern(QSGGeometry::StreamPattern);
                node->setGeometry(g);
                node->setFlag(QSGNode::OwnsGeometry);
                node->setMaterial(new QSGVertexColorMaterial);
                node->setFlag(QSGNode::OwnsMaterial);
                root->appendChildNode(node);
            }
            auto *g=node->geometry();
            if (g->vertexCount()!=count) g->allocate(count);
            auto *out=g->vertexDataAsColoredPoint2D();
            for (size_t i=start/3;i<std::min(end,surfaceVertices)/3;++i)
                out=std::copy_n(surfaces[i].v,3,out);
            if (end>surfaceVertices)
                std::copy(edges.begin()+(std::max(start,surfaceVertices)-surfaceVertices),
                          edges.begin()+(end-surfaceVertices),out);
            g->markVertexDataDirty();
            node->markDirty(QSGNode::DirtyGeometry);
        }
        while (child) {
            auto *next=child->nextSibling();
            root->removeChildNode(child);
            delete child;
            child=next;
        }
        return root;
    }
};

class Wave : public QQuickPaintedItem {
    Q_OBJECT
public:
    Q_INVOKABLE void attach(QObject *object, QColor tint) {
        auto source = qobject_cast<Source *>(object);
        if (!source) return;
        data = &source->data;
        color = tint;
        update();
    }
    Q_INVOKABLE void setStyle(const QString &style) {
        scatter = style == QStringLiteral("散点");
        step = style == QStringLiteral("阶跃");
        refresh();
    }
    Q_INVOKABLE void setLineWidth(double w) {
        lineWidth = qBound(0.5, w, 5.0);
        update();
    }
    Q_INVOKABLE void selectAxis(int channel, double zoom, double pan, const QVariantList &range) {
        axis.clear();
        for (const auto &v : range) axis.push_back(v.toDouble());
        select(channel, zoom, pan);
    }
    Q_INVOKABLE void select(int channel, double zoom, double pan) {
        index = channel;
        scale = zoom;
        offset = pan;
        refresh();
    }
    Q_INVOKABLE QString sample(double fraction) const {
        return data ? text(data->cursor(index, scale, offset, fraction)) : QString();
    }
    void refresh() {
        const double w = width();
        if (!data || w < 1) return;
        const double h = height();
        auto samples = axis.empty() ? data->points(index, int(w), scale, offset)
            : data->scaled_points(index, int(w), scale, offset, rust::Slice<const double>(axis.data(), axis.size()));
        if (samples.empty() && line.isEmpty()) return;
        line.clear();
        line.reserve(step ? int(samples.size()) * 2 : int(samples.size()));
        for (auto p : samples) {
            if (!std::isfinite(p.y) || !std::isfinite(p.x)) continue;
            if (step && !line.isEmpty()) line << QPointF(p.x * w, line.last().y());
            line << QPointF(p.x * w, p.y * h);
        }
        update();
    }
    void paint(QPainter *p) override {
        p->setRenderHint(QPainter::Antialiasing);
        p->setPen(QPen(color, lineWidth));
        if (line.size() == 1) p->drawEllipse(line.first(), 2, 2);
        else if (scatter) p->drawPoints(line);
        else p->drawPolyline(line);
    }
protected:
    void geometryChange(const QRectF &now, const QRectF &old) override {
        QQuickPaintedItem::geometryChange(now, old);
        if (now.size() != old.size()) refresh();
    }
    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *d) override {
        if (window()->rendererInterface()->graphicsApi() == QSGRendererInterface::Software)
            return QQuickPaintedItem::updatePaintNode(old, d);
        if (line.isEmpty()) { delete old; return nullptr; }
        auto node = static_cast<QSGGeometryNode *>(old);
        if (!node) {
            node = new QSGGeometryNode;
            node->setGeometry(new QSGGeometry(QSGGeometry::defaultAttributes_Point2D(), 0));
            node->setFlag(QSGNode::OwnsGeometry);
            auto material = new QSGFlatColorMaterial;
            material->setColor(color);
            node->setMaterial(material);
            node->setFlag(QSGNode::OwnsMaterial);
        } else if (auto *mat = static_cast<QSGFlatColorMaterial *>(node->material()); mat && mat->color() != color) {
            mat->setColor(color);
            node->markDirty(QSGNode::DirtyMaterial);
        }
        auto g = node->geometry();
        g->setDrawingMode(scatter || line.size() == 1 ? QSGGeometry::DrawPoints : QSGGeometry::DrawLineStrip);
        g->allocate(line.size());
        auto vertices = g->vertexDataAsPoint2D();
        for (auto p : line) (vertices++)->set(p.x(), p.y());
        node->markDirty(QSGNode::DirtyGeometry);
        return node;
    }
private:
    const Recording *data = nullptr;
    QColor color{"#62dfce"};
    QPolygonF line;
    int index = 0;
    std::vector<double> axis;
    bool scatter = false, step = false;
    double scale = 1, offset = 0, lineWidth = 1.4;
};

static int smokeOpen(QGuiApplication &app, QQuickWindow *window, Source &recording) {
    auto *button = window->findChild<QObject *>("openProject");
    if (!button) return 1;
    recording.setProperty("smokeOpen", true);
    QObject::connect(&recording, &Source::openFinished, window, [](const QString &error) {
        qInfo() << "Open project:" << (error.isEmpty() ? QStringLiteral("started") : error);
        QCoreApplication::exit(error.isEmpty() ? 0 : 1);
    });
    const auto url = QUrl::fromLocalFile(qEnvironmentVariable("LIVEDEBUG_SMOKE_OPEN"));
    if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_MONITOR") || qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_REPLAY")) {
        QVariant ok;
        const auto symbol = qEnvironmentVariable("LIVEDEBUG_SMOKE_WATCH");
        if (!QMetaObject::invokeMethod(window,"exerciseSession",Q_RETURN_ARG(QVariant,ok),
                                      Q_ARG(QVariant,QVariant(symbol)), Q_ARG(QVariant, qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_REPLAY") ? QVariant(url) : QVariant())) || !ok.toBool()) return 1;
    } else if (!QMetaObject::invokeMethod(button, "loadFile", Q_ARG(QVariant, QVariant(url)))) return 1;
    QTimer::singleShot(15000, window, [] { QCoreApplication::exit(1); });
    return app.exec();
}

static bool smokeRecord(QQuickWindow *window, Source &source) {
    auto *button = window->findChild<QObject *>("recordButton");
    if (!button || !source.data.live()) return false;
    QVariant ok;
    const auto url = QUrl::fromLocalFile(qEnvironmentVariable("LIVEDEBUG_SMOKE_RECORD"));
    if (!QMetaObject::invokeMethod(button,"begin",Q_RETURN_ARG(QVariant,ok),Q_ARG(QVariant,QVariant(url))) || !ok.toBool()) return false;
    QTimer::singleShot(450, window, [button,&source] {
        const auto rows = source.data.capture_rows();
        QVariant ended;
        QMetaObject::invokeMethod(button,"finish",Q_RETURN_ARG(QVariant,ended));
        qInfo() << "Recorded frames:" << rows;
        if (rows < 2 || !ended.toBool() || !source.capturePath().isEmpty()) QCoreApplication::exit(1);
    });
    return true;
}

static void registerComponents() {
    Q_INIT_RESOURCE(desktop);
    qmlRegisterSingletonType(QUrl(QStringLiteral("qrc:/desktop/Theme.qml")), "LiveDebug", 1, 0, "Theme");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/PillButton.qml")), "LiveDebug", 1, 0, "PillButton");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/ThemedCheckBox.qml")), "LiveDebug", 1, 0, "ThemedCheckBox");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/ThemedComboBox.qml")), "LiveDebug", 1, 0, "ThemedComboBox");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/ThemedTextField.qml")), "LiveDebug", 1, 0, "ThemedTextField");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/ThemedSpinBox.qml")), "LiveDebug", 1, 0, "ThemedSpinBox");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/ThemedSlider.qml")), "LiveDebug", 1, 0, "ThemedSlider");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/ThemedColorDialog.qml")), "LiveDebug", 1, 0, "ThemedColorDialog");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/GlassPanel.qml")), "LiveDebug", 1, 0, "GlassPanel");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/PopupMotion.qml")), "LiveDebug", 1, 0, "PopupMotion");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/AuraBackdrop.qml")), "LiveDebug", 1, 0, "AuraBackdrop");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/ThemedMenu.qml")), "LiveDebug", 1, 0, "ThemedMenu");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/ThemedMenuItem.qml")), "LiveDebug", 1, 0, "ThemedMenuItem");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/ThemedMenuSeparator.qml")), "LiveDebug", 1, 0, "ThemedMenuSeparator");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/ThemedFileDialog.qml")), "LiveDebug", 1, 0, "ThemedFileDialog");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/TargetPopover.qml")), "LiveDebug", 1, 0, "TargetPopover");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/HistoryDialog.qml")), "LiveDebug", 1, 0, "HistoryDialog");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/AnalysisDialog.qml")), "LiveDebug", 1, 0, "AnalysisDialog");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/MathView.qml")), "LiveDebug", 1, 0, "MathView");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/BlackBox.qml")), "LiveDebug", 1, 0, "BlackBox");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/ExperimentDesk.qml")), "LiveDebug", 1, 0, "ExperimentDesk");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/ExperimentDiff.qml")), "LiveDebug", 1, 0, "ExperimentDiff");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/LabView.qml")), "LiveDebug", 1, 0, "LabView");
     qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/IdentifyView.qml")), "LiveDebug", 1, 0, "IdentifyView");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/LabPlot.qml")), "LiveDebug", 1, 0, "LabPlot");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/ResponseView.qml")), "LiveDebug", 1, 0, "ResponseView");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/TuningPanel.qml")), "LiveDebug", 1, 0, "TuningPanel");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/ExperimentPlot.qml")), "LiveDebug", 1, 0, "ExperimentPlot");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/AnalysisTools.qml")), "LiveDebug", 1, 0, "AnalysisTools");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/TopSnapBar.qml")), "LiveDebug", 1, 0, "TopSnapBar");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/SettingsDialog.qml")), "LiveDebug", 1, 0, "SettingsDialog");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/UpdateDialog.qml")), "LiveDebug", 1, 0, "UpdateDialog");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/TreeListView.qml")), "LiveDebug", 1, 0, "TreeListView");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/HudCapsule.qml")), "LiveDebug", 1, 0, "HudCapsule");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/SymbolPaletteDialog.qml")), "LiveDebug", 1, 0, "SymbolPaletteDialog");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/RecordButton.qml")), "LiveDebug", 1, 0, "RecordButton");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/OpenProject.qml")), "LiveDebug", 1, 0, "OpenProject");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/SvdView.qml")), "LiveDebug", 1, 0, "SvdView");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/MemView.qml")), "LiveDebug", 1, 0, "MemView");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/RttView.qml")), "LiveDebug", 1, 0, "RttView");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/ReplayBar.qml")), "LiveDebug", 1, 0, "ReplayBar");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/LogDrawer.qml")), "LiveDebug", 1, 0, "LogDrawer");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/XyView.qml")), "LiveDebug", 1, 0, "XyView");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/FftView.qml")), "LiveDebug", 1, 0, "FftView");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/PoseView.qml")), "LiveDebug", 1, 0, "PoseView");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/WaveView.qml")), "LiveDebug", 1, 0, "WaveView");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/WorkspacePanel.qml")), "LiveDebug", 1, 0, "WorkspacePanel");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/PoseDialog.qml")), "LiveDebug", 1, 0, "PoseDialog");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/FitDialog.qml")), "LiveDebug", 1, 0, "FitDialog");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/FaultDialog.qml")), "LiveDebug", 1, 0, "FaultDialog");
    qmlRegisterType(QUrl(QStringLiteral("qrc:/desktop/AiBridgeDialog.qml")), "LiveDebug", 1, 0, "AiBridgeDialog");
    qmlRegisterType<PoseGeometry>("LiveDebug", 1, 0, "PoseGeometry");
    qmlRegisterType<LabCurve>("LiveDebug", 1, 0, "LabCurve");
    qmlRegisterType<Wave>("LiveDebug", 1, 0, "Wave");
}

int run_view(rust::Box<Recording> data, rust::Str source, bool smoke) {
    // Bypass Qt 6.9.2 QV4 BaselineJIT stack-root GC segfaults (collectFromJSStack) with ~0.5% JS overhead
    // since all heavy DSP/rendering runs in native Rust & C++.
    if (!qEnvironmentVariableIsSet("QV4_FORCE_INTERPRETER"))
        qputenv("QV4_FORCE_INTERPRETER", "1");
    int argc = 1;
    char name[] = "livedebug-quick";
    char *argv[] = {name, nullptr};
    QGuiApplication app(argc, argv);
    registerComponents();
    Source recording(*data);
    QQmlEngine::setObjectOwnership(&recording, QQmlEngine::CppOwnership);
    QQmlApplicationEngine engine;
    QStringList channels;
    for (const auto &s : data->names()) channels << text(s);
    engine.setInitialProperties({{"channels", channels}, {"live", data->live()},
                                 {"recording", QVariant::fromValue<QObject *>(&recording)},
                                 {"startTime", data->start_time()}, {"duration", data->duration()}});
    engine.loadData(QByteArray(source.data(), source.size()));
    if (engine.rootObjects().isEmpty()) return 1;
    auto window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    if (!window) return 1;
    if (smoke && qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_RECENT")) {
        QVariant count;
        auto *button = window->findChild<QObject *>("openProject");
        if (!button || !QMetaObject::invokeMethod(button,"showRecent",Q_RETURN_ARG(QVariant,count))) return 1;
        qInfo() << "Recent projects:" << count.toInt();
        if (count.toInt()!=qEnvironmentVariableIntValue("LIVEDEBUG_SMOKE_RECENT")) return 1;
    }
    if (smoke && qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_RECORD") && !smokeRecord(window,recording)) return 1;
    if (smoke && qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_OPEN")) return smokeOpen(app,window,recording);
    if (smoke) {
        QTimer::singleShot(100, window, [window] {
            QMetaObject::invokeMethod(window, "exercise");
        });
        QTimer::singleShot(250, window, [window] {
            QMetaObject::invokeMethod(window, "resetView");
        });
        auto check = new QTimer(window);
        check->setInterval(200);
        QObject::connect(check, &QTimer::timeout, window, [window, check, &recording] {
            auto plot = window->findChild<QQuickItem *>("plot");
            if (!plot) return QCoreApplication::exit(1);
            const auto image = window->grabWindow().convertToFormat(QImage::Format_RGB32);
            const auto bounds = plot->mapRectToScene(plot->boundingRect());
            const auto area = QRectF(bounds.topLeft() * image.devicePixelRatio(),
                                     bounds.size() * image.devicePixelRatio()).toAlignedRect()
                                     .intersected(image.rect());
            int pixels = 0;
            for (int y = area.top(); y <= area.bottom(); ++y)
                for (int x = area.left(); x <= area.right(); ++x) {
                    auto c = image.pixelColor(x, y);
                    if (c.green() > 155 && c.green() - c.red() > 60) ++pixels;
                }
            if (recording.data.live()) {
                const auto error = window->property("failure").toString();
                if (!error.isEmpty()) {
                    qWarning() << error;
                    return QCoreApplication::exit(1);
                }
                if (recording.duration() < 1.5) return;
                if (recording.rate() <= 0) return;
                qInfo() << "Live samples/s:" << recording.rate();
            }
            if (!pixels) return;
            check->stop();
            qInfo() << "Wave pixels:" << pixels << "API:" << window->rendererInterface()->graphicsApi();
            QVariant sample;
            QMetaObject::invokeMethod(window, "firstSample", Q_RETURN_ARG(QVariant, sample));
            QCoreApplication::exit(pixels && !sample.toString().isEmpty() ? 0 : 1);
        });
        QTimer::singleShot(350, check, [check] { check->start(); });
        QTimer::singleShot(3500, window, [] { QCoreApplication::exit(1); });
    }
    return app.exec();
}
class ProjectWriter : public QObject {
    Q_OBJECT
public:
    Q_SIGNAL void savedProject(const QString &path);
    explicit ProjectWriter(rust::Str input) : snapshot(input) {}
    Q_INVOKABLE QString saveAs(const QString &edits, const QUrl &url) {
        return saveAsLive(QString(), edits, url);
    }
    Q_INVOKABLE QString saveAsLive(const QString &liveSnapshot, const QString &edits, const QUrl &url) {
        try {
            const std::string owned = liveSnapshot.toStdString();
            const rust::Str snap = liveSnapshot.isEmpty() ? snapshot : rust::Str(owned.data(), owned.size());
            const auto saved = text(save_as(snap, edits.toStdString(), url.toLocalFile().toStdString()));
            if (!property("smoke").toBool()) emit savedProject(saved);
            return saved;
        } catch (const std::exception &e) {
            return QStringLiteral("保存失败 · ") + QString::fromUtf8(e.what());
        }
    }
    Q_INVOKABLE QString save(const QString &edits) {
        return saveLive(QString(), edits);
    }
    Q_INVOKABLE QString saveLive(const QString &liveSnapshot, const QString &edits) {
        try {
            const std::string owned = liveSnapshot.toStdString();
            const rust::Str snap = liveSnapshot.isEmpty() ? snapshot : rust::Str(owned.data(), owned.size());
            const auto saved = text(save_copy(snap, edits.toStdString()));
            if (!property("smoke").toBool()) emit savedProject(saved);
            return saved;
        } catch (const std::exception &e) {
            return QStringLiteral("保存失败 · ") + QString::fromUtf8(e.what());
        }
    }
private:
    rust::Str snapshot;
};
#include "view.moc"

int run_project(rust::Box<Recording> data, rust::Str json, rust::Str source, bool smoke) {
    // Bypass Qt 6.9.2 QV4 BaselineJIT stack-root GC segfaults (collectFromJSStack) with ~0.5% JS overhead
    // since all heavy DSP/rendering runs in native Rust & C++.
    if (!qEnvironmentVariableIsSet("QV4_FORCE_INTERPRETER"))
        qputenv("QV4_FORCE_INTERPRETER", "1");
    int argc = 1;
    char name[] = "livedebug-quick";
    char *argv[] = {name, nullptr};
    QGuiApplication app(argc, argv);
    registerComponents();
    Source recording(*data);
    QQmlEngine::setObjectOwnership(&recording, QQmlEngine::CppOwnership);
    QStringList channels;
    for (const auto &name : data->names()) channels << text(name);
    ProjectWriter writer(json);
    QQmlEngine::setObjectOwnership(&writer, QQmlEngine::CppOwnership);
    writer.setProperty("smoke", smoke);
    QObject::connect(&writer,&ProjectWriter::savedProject,&recording,[&recording](const QString &path) {
        recording.recent("add",path);
    });
    QQmlApplicationEngine engine;
    engine.setInitialProperties({{"recording",QVariant::fromValue<QObject *>(&recording)},
                                 {"channels",channels},{"smokeMode",smoke},{"writer", QVariant::fromValue<QObject *>(&writer)}, {"snapshot", QString::fromUtf8(json.data(), json.size())}});
    engine.loadData(QByteArray(source.data(), source.size()));
    if (engine.rootObjects().isEmpty()) return 1;
    auto window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    if (!window) return 1;
    QTimer bridgeTimer;
    bridgeTimer.setTimerType(Qt::PreciseTimer);
    QObject::connect(&bridgeTimer, &QTimer::timeout, window, [window, &recording, &bridgeTimer] {
        for (int i = 0; i < 8; ++i) {
            const auto request = recording.guiBridgePoll();
            if (request.isEmpty()) break;
            QMetaObject::invokeMethod(window, "dispatchAi", Q_ARG(QVariant, request));
        }
        const int interval = gui_bridge_interval();
        if (bridgeTimer.interval() != interval) bridgeTimer.setInterval(interval);
    });
    bridgeTimer.start(gui_bridge_interval());
    QObject::connect(&app, &QCoreApplication::aboutToQuit, &recording, [&recording] {
        recording.guiBridgeStop();
    });
    if (!smoke) {
        recording.recent("add", window->property("projectSource").toString());
    }
    if (smoke && qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_MOCK"))
        window->setProperty("targetProbe", QStringLiteral("mock"));
    if (smoke && qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_EDITOR")) {
        const auto editor = [window](const QString &language) {
            QVariant result;
            QMetaObject::invokeMethod(window, "exerciseEditor", Q_RETURN_ARG(QVariant, result),
                                      Q_ARG(QVariant, QVariant(language)));
            return result.toBool();
        };
        QTimer::singleShot(250, window, [editor] {
            if (!editor(qEnvironmentVariable("LIVEDEBUG_SMOKE_EDITOR"))) QCoreApplication::exit(1);
        });
        QTimer::singleShot(2200, window, [editor,window] {
            const bool ok=editor("check");
            qInfo() << "Editor" << ok;
            const auto path=qEnvironmentVariable("LIVEDEBUG_SMOKE_SCREENSHOT");
            QTimer::singleShot(350,window,[window,path,ok] {
                if (!path.isEmpty()) window->grabWindow().save(path);
                QCoreApplication::exit(ok ? 0 : 1);
            });
        });
        return app.exec();
    }
    if (smoke && qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_AI")) {
        const auto started = text(gui_bridge_start(*data, 0, false));
        qInfo().noquote() << "AI_SMOKE" << started;
        recording.guiBridgeInjectShadow();
        QTimer::singleShot(5000, window, [window, &recording] {
            QVariant result;
            QMetaObject::invokeMethod(window, "aiDemoBound", Q_RETURN_ARG(QVariant, result));
            const bool bound = result.toBool();
            qInfo() << "AI virtual channel bound" << bound << recording.guiBridgeStatus();
            QCoreApplication::exit(bound ? 0 : 1);
        });
        return app.exec();
    }
    if (smoke && qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_RECORD") && !smokeRecord(window,recording)) return 1;
    if (smoke && (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_OPEN") || qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_MONITOR"))) return smokeOpen(app,window,recording);
    if (smoke) {
        const bool history = qEnvironmentVariableIntValue("LIVEDEBUG_SMOKE_HISTORY") == 1;
        if (history) recording.setRetention(10.0, true);
        const bool scopeSmoke = qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_SCOPE");
        QTimer::singleShot(history ? 13000 : scopeSmoke ? 3500 : 700, window, [window, &recording, history, scopeSmoke] {
            if (scopeSmoke) {
                QVariant ok;
                QMetaObject::invokeMethod(window, "exerciseScope", Q_RETURN_ARG(QVariant, ok));
                qInfo() << "Scope" << ok << "Hz" << recording.rate() << "UI FPS" << window->property("uiFps")
                        << recording.samplingQuality();
                const auto path = qEnvironmentVariable("LIVEDEBUG_SMOKE_SCREENSHOT");
                if (!path.isEmpty()) window->grabWindow().save(path);
                return QCoreApplication::exit(ok.toBool() ? 0 : 1);
            }
            if (history) {
                qInfo() << "Archived through" << recording.archiveEnd() << "of" << recording.duration();
                if (recording.archiveEnd() <= 0 || recording.start() != 0) return QCoreApplication::exit(1);
            }
            if (recording.data.live()) {
                const auto error = window->property("failure").toString();
                if (!error.isEmpty() || recording.rate() <= 0) {
                    qWarning() << (error.isEmpty() ? QStringLiteral("No live samples received") : error);
                    return QCoreApplication::exit(1);
                }
            }
            if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_CLOSE_WINDOW")) {
                QVariant closed;
                QMetaObject::invokeMethod(window,"exerciseCloseWindow",Q_RETURN_ARG(QVariant,closed),
                    Q_ARG(QVariant,QVariant(qEnvironmentVariableIntValue("LIVEDEBUG_SMOKE_CLOSE_WINDOW"))));
                if (!closed.toBool()) return QCoreApplication::exit(1);
            }
            if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_ARRANGE")) {
                QVariant arranged;
                QMetaObject::invokeMethod(window,"exerciseArrange",Q_RETURN_ARG(QVariant,arranged),
                    Q_ARG(QVariant,QVariant(qEnvironmentVariable("LIVEDEBUG_SMOKE_ARRANGE"))));
                if (!arranged.toBool()) return QCoreApplication::exit(1);
            }
            if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_MODEL")) {
                QVariant changed;
                QMetaObject::invokeMethod(window,"exerciseAppearance",Q_RETURN_ARG(QVariant,changed),
                    Q_ARG(QVariant,QVariant(qEnvironmentVariable("LIVEDEBUG_SMOKE_MODEL"))));
                if (!changed.toBool()) return QCoreApplication::exit(1);
            }
            if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_NEW_POSE")) {
                QVariant created;
                QMetaObject::invokeMethod(window,"exercisePose",Q_RETURN_ARG(QVariant,created));
                if (!created.toBool()) return QCoreApplication::exit(1);
            }
            if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_SVD")) {
                const auto svdFile = qEnvironmentVariable("LIVEDEBUG_SMOKE_SVD_FILE");
                QVariant started;
                QMetaObject::invokeMethod(window, "exerciseSvd", Q_RETURN_ARG(QVariant, started),
                    Q_ARG(QVariant, QVariant(svdFile)));
                if (!started.toBool()) return QCoreApplication::exit(1);
                QTimer::singleShot(350, window, [window] {
                    QVariant ok;
                    QMetaObject::invokeMethod(window, "verifySvd", Q_RETURN_ARG(QVariant, ok));
                    qInfo() << "SVD verified:" << ok.toBool();
                    if (!ok.toBool()) return QCoreApplication::exit(1);
                    if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_SAVE_AS")) {
                        const auto url = QUrl::fromLocalFile(qEnvironmentVariable("LIVEDEBUG_SMOKE_SAVE_AS"));
                        QVariant saved;
                        QMetaObject::invokeMethod(window, "saveCopy", Q_RETURN_ARG(QVariant, saved), Q_ARG(QVariant, QVariant(url)));
                        qInfo() << "Save as:" << saved.toString();
                        if (saved.toString().isEmpty() || saved.toString().startsWith(QStringLiteral("保存失败"))) return QCoreApplication::exit(1);
                    }
                    QCoreApplication::exit(!window->grabWindow().isNull() ? 0 : 1);
                });
                return;
            }
            if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_THEME")) {
                QVariant ok;
                QMetaObject::invokeMethod(window, "exerciseTheme", Q_RETURN_ARG(QVariant, ok));
                qInfo() << "Theme settings verified:" << ok.toBool();
                if (!ok.toBool()) return QCoreApplication::exit(1);
            }
            if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_BLANK_DIR")) {
                const auto dir = qEnvironmentVariable("LIVEDEBUG_SMOKE_BLANK_DIR");
                const auto elfPath = qEnvironmentVariable("LIVEDEBUG_SMOKE_BLANK_ELF");
                window->resize(1440, 900);
                auto clickPoint = [window](const QVariant &ptVar) -> bool {
                    const auto list = ptVar.value<QJSValue>().toVariant().toList();
                    if (list.size() != 2) return false;
                    const QPointF pos(list[0].toDouble(), list[1].toDouble());
                    for (auto type : {QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
                        QMouseEvent ev(type, pos, window->mapToGlobal(pos), Qt::LeftButton,
                            type == QEvent::MouseButtonRelease ? Qt::NoButton : Qt::LeftButton, Qt::NoModifier);
                        QCoreApplication::sendEvent(window, &ev);
                    }
                    return true;
                };
                struct StepSpec { const char *name; int delayMs; const char *shot; };
                const QList<StepSpec> steps{
                    {"load_elf", 200, nullptr},
                    {"open_plus_menu", 220, "blank_01_plus_menu.png"},
                    {"spawn_before_connect", 480, "blank_02_pre_connect.png"},
                    {"connect_and_add_vars", 750, "blank_03_live_wave_hud_menu.png"},
                    {"prepare_drag", 220, nullptr},
                    {"drag_wave", 100, nullptr},
                    {"drag_fft", 100, nullptr},
                    {"drag_xy", 100, nullptr},
                    {"drag_y", 100, nullptr},
                    {"drag_replace", 100, nullptr},
                    {"drag_pose", 100, nullptr},
                    {"drag_ambiguous", 100, nullptr},
                    {"bind_pose_and_verify", 600, "blank_04_live_pose3d_svd.png"},
                    {"test_palette_expand", 260, "blank_05_palette_expanded.png"},
                    {"prep_hud_expand", 420, nullptr},
                    {"test_hud_expand", 360, "blank_06_hud_expanded.png"},
                    {"save_and_disconnect", 550, nullptr},
                    {"verify_rerun_and_disconnect", 600, nullptr},
                    {"verify_reconnected_and_drawers", 300, nullptr},
                    {"test_drawer_wheel_isolation", 260, "blank_07_drawer_wave.png"},
                    {"drawer_pose_test", 360, "blank_08_drawer_pose.png"},
                    {"drawer_xy_test", 420, "blank_09_drawer_xy.png"},
                    {"drawer_fft_test", 520, "blank_10_drawer_fft.png"},
                    {"prep_ab_tm_test", 220, nullptr},
                    {"send_plain_left_click_wave", 160, nullptr},
                    {"verify_no_left_click_and_open_ab_tm", 320, "blank_11_ab_timemachine_live.png"},
                    {"verify_tm_replay_and_resume", 260, "blank_12_ab_timemachine_replay.png"},
                    {"resume_and_final_disconnect", 340, nullptr},
                    {"open_log_and_prompt", 350, nullptr},
                    {"verify_log_and_prompt", 100, nullptr}
                };
                auto idx = std::make_shared<int>(0);
                auto runStep = std::make_shared<std::function<void()>>();
                *runStep = [window, dir, elfPath, steps, idx, runStep, clickPoint]() {
                    if (*idx >= steps.size()) {
                        QCoreApplication::exit(0);
                        return;
                    }
                    const auto spec = steps.at(*idx);
                    if (QLatin1String(spec.name).startsWith(QLatin1String("drag_"))) {
                        const QString kind = QString::fromLatin1(spec.name).mid(5);
                        auto drag = [window, kind](bool release) {
                            QVariant result;
                            QMetaObject::invokeMethod(window, "smokeDragPoint", Q_RETURN_ARG(QVariant, result),
                                Q_ARG(QVariant, QVariant(kind)), Q_ARG(QVariant, QVariant(release)));
                            const auto coords = result.value<QJSValue>().toVariant().toList();
                            if (coords.size() != 2) return false;
                            const QPointF pos(coords[0].toDouble(), coords[1].toDouble());
                            if (release) {
                                QMouseEvent move(QEvent::MouseMove, pos, window->mapToGlobal(pos),
                                    Qt::NoButton, Qt::LeftButton, Qt::NoModifier);
                                QCoreApplication::sendEvent(window, &move);
                            }
                            QMouseEvent ev(release ? QEvent::MouseButtonRelease : QEvent::MouseButtonPress,
                                pos, window->mapToGlobal(pos), Qt::LeftButton,
                                release ? Qt::NoButton : Qt::LeftButton, Qt::NoModifier);
                            QCoreApplication::sendEvent(window, &ev);
                            return true;
                        };
                        if (!drag(false)) { QCoreApplication::exit(1); return; }
                        QTimer::singleShot(380, window, [window, kind, drag, idx, runStep]() {
                            if (!drag(true)) {
                                qWarning() << "HUD hold failed" << kind;
                                QCoreApplication::exit(1);
                                return;
                            }
                            QVariant ok;
                            QMetaObject::invokeMethod(window, "smokeDragResult", Q_RETURN_ARG(QVariant, ok),
                                Q_ARG(QVariant, QVariant(kind)));
                            qInfo() << "HUD drag" << kind << ok.toBool();
                            if (!ok.toBool()) { QCoreApplication::exit(1); return; }
                            ++*idx;
                            QTimer::singleShot(180, window, [runStep]() { (*runStep)(); });
                        });
                        return;
                    }
                    if (QLatin1String(spec.name) == QLatin1String("test_palette_expand")) {
                        auto verifyPaletteClick = [&](const QString &query, const QString &parentKey, const QString &expectedChild) -> bool {
                            QMetaObject::invokeMethod(window, "paletteOpenForExpand", Q_ARG(QVariant, QVariant(query)));
                            QCoreApplication::processEvents();
                            QVariant pt;
                            QMetaObject::invokeMethod(window, "paletteCaretPoint", Q_RETURN_ARG(QVariant, pt), Q_ARG(QVariant, QVariant(parentKey)));
                            if (!clickPoint(pt)) { qWarning() << "No palette caret for" << parentKey; return false; }
                            QCoreApplication::processEvents();
                            QVariant found;
                            QMetaObject::invokeMethod(window, "paletteHasKey", Q_RETURN_ARG(QVariant, found), Q_ARG(QVariant, QVariant(expectedChild)));
                            qInfo() << "Palette click" << parentKey << "->" << expectedChild << found.toBool();
                            return found.toBool();
                        };
                        bool ok = verifyPaletteClick("dji_mottor", "dji_mottor", "dji_mottor[0]")
                               && verifyPaletteClick("dji_mottor", "dji_mottor[0]", "dji_mottor[0].Pos")
                               && verifyPaletteClick("pxCurrentTCB", "pxCurrentTCB", "pxCurrentTCB->xStateListItem")
                               && verifyPaletteClick("pxCurrentTCB", "pxCurrentTCB->xStateListItem", "pxCurrentTCB->xStateListItem.xItemValue")
                               && verifyPaletteClick("pxCurrentTCB", "pxCurrentTCB->pcTaskName", "pxCurrentTCB->pcTaskName[0]");
                        if (!ok) { QCoreApplication::exit(1); return; }
                    } else if (QLatin1String(spec.name) == QLatin1String("prep_hud_expand")) {
                        QMetaObject::invokeMethod(window, "paletteClose");
                        QVariant hudOk;
                        QMetaObject::invokeMethod(window, "hudPrepExpandTest", Q_RETURN_ARG(QVariant, hudOk));
                        if (!hudOk.toBool()) { QCoreApplication::exit(1); return; }
                    } else if (QLatin1String(spec.name) == QLatin1String("test_hud_expand")) {
                        auto verifyHudClick = [&](const QString &parentKey, const QString &expectedChild) -> bool {
                            QVariant pt;
                            QMetaObject::invokeMethod(window, "hudCaretPoint", Q_RETURN_ARG(QVariant, pt), Q_ARG(QVariant, QVariant(parentKey)));
                            if (!clickPoint(pt)) { qWarning() << "No HUD caret for" << parentKey; return false; }
                            QCoreApplication::processEvents();
                            QVariant found;
                            QMetaObject::invokeMethod(window, "hudHasKey", Q_RETURN_ARG(QVariant, found), Q_ARG(QVariant, QVariant(expectedChild)));
                            qInfo() << "HUD click" << parentKey << "->" << expectedChild << found.toBool();
                            return found.toBool();
                        };
                        bool hok = verifyHudClick("dji_mottor", "dji_mottor[0]")
                                && verifyHudClick("dji_mottor[0]", "dji_mottor[0].Pos")
                                && verifyHudClick("pxCurrentTCB", "pxCurrentTCB->pcTaskName")
                                && verifyHudClick("pxCurrentTCB->pcTaskName", "pxCurrentTCB->pcTaskName[0]")
                                && verifyHudClick("@0x20007588", "@0x20007588[0]");
                        if (!hok) { QCoreApplication::exit(1); return; }
                    } else if (QLatin1String(spec.name) == QLatin1String("test_drawer_wheel_isolation")) {
                        QVariant info1;
                        QMetaObject::invokeMethod(window, "waveDrawerPointAndSpan", Q_RETURN_ARG(QVariant, info1));
                        const auto l1 = info1.value<QJSValue>().toVariant().toList();
                        if (l1.size() != 3) { qWarning() << "Missing wave drawer probe"; QCoreApplication::exit(1); return; }
                        const QPointF wpos(l1[0].toDouble(), l1[1].toDouble());
                        const double spanBefore = l1[2].toDouble();
                        QWheelEvent wev(wpos, window->mapToGlobal(wpos), QPoint(0, 0), QPoint(0, 120),
                            Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
                        QCoreApplication::sendEvent(window, &wev);
                        QCoreApplication::processEvents();
                        QVariant info2;
                        QMetaObject::invokeMethod(window, "waveDrawerPointAndSpan", Q_RETURN_ARG(QVariant, info2));
                        const double spanAfter = info2.value<QJSValue>().toVariant().toList().value(2).toDouble();
                        qInfo() << "Drawer wheel isolation:" << spanBefore << "->" << spanAfter;
                        if (qAbs(spanAfter - spanBefore) > 1e-6) {
                            qWarning() << "Wheel leaked through Wave drawer!";
                            QCoreApplication::exit(1);
                            return;
                        }
                    } else if (QLatin1String(spec.name) == QLatin1String("send_plain_left_click_wave")) {
                        const QPointF pos(window->width() * 0.45, window->height() * 0.45);
                        for (auto type : {QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
                            QMouseEvent ev(type, pos, window->mapToGlobal(pos), Qt::LeftButton,
                                type == QEvent::MouseButtonRelease ? Qt::NoButton : Qt::LeftButton, Qt::NoModifier);
                            QCoreApplication::sendEvent(window, &ev);
                        }
                        QCoreApplication::processEvents();
                    } else {
                        QVariant res;
                        QMetaObject::invokeMethod(window, "exerciseBlankStep",
                            Q_RETURN_ARG(QVariant, res),
                            Q_ARG(QVariant, QVariant(QString::fromLatin1(spec.name))),
                            Q_ARG(QVariant, QVariant(elfPath)),
                            Q_ARG(QVariant, QVariant(dir)));
                        qInfo() << "Blank step" << spec.name << "=>" << res.toString();
                        if (!res.toString().startsWith(QStringLiteral("OK"))) {
                            QCoreApplication::exit(1);
                            return;
                        }
                    }
                    QTimer::singleShot(spec.delayMs, window, [window, dir, spec, idx, runStep]() {
                        if (spec.shot) {
                            const auto path = dir + "/" + QString::fromLatin1(spec.shot);
                            const bool saved = window->grabWindow().save(path);
                            qInfo() << "Blank shot:" << spec.shot << saved << path;
                            if (!saved) { QCoreApplication::exit(1); return; }
                        }
                        (*idx)++;
                        (*runStep)();
                    });
                };
                QTimer::singleShot(250, window, [runStep]() { (*runStep)(); });
                return;
            }
            if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_AUDIT_DIR")) {
                const auto dir = qEnvironmentVariable("LIVEDEBUG_SMOKE_AUDIT_DIR");
                window->resize(1440, 900);
                const QStringList views{
                    "00_empty", "01_target", "02_filedlg", "04_wave_drawer",
                    "05_symbol_palette", "06_pose3d_drawer", "07_xy_drawer",
                    "08_fft_drawer", "09_svd", "10_mem", "11_aibridge",
                    "12_settings_theme", "12_settings_motion", "12_settings_editor",
                    "12_settings_picker", "13_settings_bg", "14_settings_acq", "15_fault"
                };
                auto idx = std::make_shared<int>(0);
                auto step = std::make_shared<std::function<void()>>();
                *step = [window, dir, views, idx, step]() {
                    if (*idx >= views.size()) {
                        QCoreApplication::exit(0);
                        return;
                    }
                    const auto name = views.at(*idx);
                    QMetaObject::invokeMethod(window, "prepareAuditView", Q_ARG(QVariant, QVariant(name)));
                    const int delayMs = (name == "09_svd" || name == "08_fft_drawer" || name == "15_fault") ? 450 : 350;
                    QTimer::singleShot(delayMs, window, [window, dir, name, idx, step]() {
                        const auto path = dir + "/" + name + ".png";
                        const bool ok = window->grabWindow().save(path);
                        qInfo() << "Audit captured:" << name << ok << path;
                        if (!ok) { QCoreApplication::exit(1); return; }
                        (*idx)++;
                        (*step)();
                    });
                };
                QTimer::singleShot(250, window, [step]() { (*step)(); });
                return;
            }
            if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_SCREENSHOT")) {
                const auto outPath = qEnvironmentVariable("LIVEDEBUG_SMOKE_SCREENSHOT");
                const bool saved = window->grabWindow().save(outPath);
                qInfo() << "Screenshot saved:" << saved << outPath;
                if (!saved) return QCoreApplication::exit(1);
            }
            if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_FAULT")) {
                QVariant ok;
                QMetaObject::invokeMethod(window, "exerciseFault", Q_RETURN_ARG(QVariant, ok));
                qInfo() << "Fault diagnosis verified:" << ok.toBool();
                if (!ok.toBool()) return QCoreApplication::exit(1);
            }
            if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_RTT")) {
                QVariant ok;
                QMetaObject::invokeMethod(window, "exerciseRtt", Q_RETURN_ARG(QVariant, ok));
                qInfo() << "RTT view verified:" << ok.toBool();
                if (!ok.toBool()) return QCoreApplication::exit(1);
            }
            if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_MEM")) {
                const auto expPath = qEnvironmentVariable("LIVEDEBUG_SMOKE_MEM_EXPORT");
                QVariant ok;
                QMetaObject::invokeMethod(window, "exerciseMem", Q_RETURN_ARG(QVariant, ok),
                    Q_ARG(QVariant, QVariant(expPath)));
                qInfo() << "Memory view verified:" << ok.toBool();
                if (!ok.toBool()) return QCoreApplication::exit(1);
            }
            if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_NEW_WAVE")) {
                QVariant created;
                QMetaObject::invokeMethod(window,"exerciseNewWave",Q_RETURN_ARG(QVariant,created));
                if (!created.toBool()) return QCoreApplication::exit(1);
            }
            if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_SAVE_AS")) {
                const auto url = QUrl::fromLocalFile(qEnvironmentVariable("LIVEDEBUG_SMOKE_SAVE_AS"));
                QVariant saved;
                QMetaObject::invokeMethod(window, "saveCopy", Q_RETURN_ARG(QVariant, saved), Q_ARG(QVariant, QVariant(url)));
                qInfo() << "Save as:" << saved.toString();
                if (saved.toString().isEmpty() || saved.toString().startsWith(QStringLiteral("保存失败"))) return QCoreApplication::exit(1);
            }
            if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_REVIEW")) {
                if (history) QMetaObject::invokeMethod(window,"seekTime",
                    Q_ARG(QVariant,QVariant(recording.archiveEnd()*0.9)));
                QTimer::singleShot(180,window,[window,&recording,history] {
                    QVariant result;
                    QMetaObject::invokeMethod(window,"reviewTestPoint",Q_RETURN_ARG(QVariant,result));
                    const auto point=result.value<QJSValue>().toVariant().toList();
                    if (point.size()!=2) return QCoreApplication::exit(1);
                    const QPointF pos(point[0].toDouble(),point[1].toDouble());
                    for (auto type : {QEvent::MouseButtonPress,QEvent::MouseButtonRelease}) {
                        QMouseEvent event(type,pos,window->mapToGlobal(pos),Qt::LeftButton,
                            type==QEvent::MouseButtonRelease ? Qt::NoButton : Qt::LeftButton,Qt::AltModifier);
                        QCoreApplication::sendEvent(window,&event);
                    }
                    const double pinned=window->property("reviewTime").toDouble();
                    const double start=recording.duration();
                    if (pinned<0 || pinned>=start || (history && pinned>recording.archiveEnd()))
                        return QCoreApplication::exit(1);
                    QTimer::singleShot(600,window,[window,&recording,pinned,start] {
                        const double end=recording.duration();
                        const double cursor=recording.start()+end*window->property("fraction").toDouble();
                        qInfo() << "Live duration" << start << end << "Review" << pinned << cursor;
                        if (end<=start || qAbs(cursor-pinned)>1e-8 || !window->property("collecting").toBool())
                            return QCoreApplication::exit(1);
                        QMetaObject::invokeMethod(window,"followLatest");
                        QCoreApplication::exit(!window->property("reviewing").toBool()
                            && window->property("fraction").toDouble()==1. ? 0 : 1);
                    });
                });
                return;
            }
            if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_TRAIL")) {
                window->setProperty("fraction",1.0);
                QTimer::singleShot(400,window,[window] {
                    QVariant result;
                    QMetaObject::invokeMethod(window,"trailTestPoints",Q_RETURN_ARG(QVariant,result));
                    const auto points=result.value<QJSValue>().toVariant().toList();
                    qInfo() << "Trail samples" << points.size();
                    if (points.size()<4) return QCoreApplication::exit(1);
                    auto send=[&](QEvent::Type type,int index) {
                        const auto row=points.at(index).toList();
                        const QPointF pos(row.at(0).toDouble(),row.at(1).toDouble());
                        QMouseEvent event(type,pos,window->mapToGlobal(pos),
                            type==QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                            type==QEvent::MouseButtonRelease ? Qt::NoButton : Qt::LeftButton,Qt::NoModifier);
                        QCoreApplication::sendEvent(window,&event);
                        QVariant visible;
                        QMetaObject::invokeMethod(window,"trailTestVisible",Q_RETURN_ARG(QVariant,visible));
                        const double actual=window->property("fraction").toDouble();
                        qInfo() << "Trail cursor" << actual << "expected" << row.at(2).toDouble();
                        return visible.toBool() && qAbs(actual-row.at(2).toDouble())<1e-8;
                    };
                    const bool ok=send(QEvent::MouseButtonPress,1) && send(QEvent::MouseMove,3)
                        && send(QEvent::MouseMove,2) && send(QEvent::MouseButtonRelease,2);
                    if (!ok) return QCoreApplication::exit(1);
                    const auto anchor=points.at(2).toList();
                    const QPointF center(anchor.at(0).toDouble(),anchor.at(1).toDouble());
                    const QPointF shift(24,17);
                    for (auto type : {QEvent::MouseButtonPress,QEvent::MouseMove,QEvent::MouseButtonRelease}) {
                        const QPointF pos=type==QEvent::MouseButtonPress ? center : center+shift;
                        QMouseEvent event(type,pos,window->mapToGlobal(pos),
                            type==QEvent::MouseMove ? Qt::NoButton : Qt::RightButton,
                            type==QEvent::MouseButtonRelease ? Qt::NoButton : Qt::RightButton,Qt::NoModifier);
                        QCoreApplication::sendEvent(window,&event);
                    }
                    QTimer::singleShot(150,window,[window,center,shift] {
                        QVariant updated;
                        QMetaObject::invokeMethod(window,"trailTestPoints",Q_RETURN_ARG(QVariant,updated));
                        const auto path=updated.value<QJSValue>().toVariant().toList();
                        if (path.empty()) return QCoreApplication::exit(1);
                        const auto end=path.last().toList();
                        const QPointF delta=QPointF(end.at(0).toDouble(),end.at(1).toDouble())-center;
                        qInfo() << "Trail pan" << delta;
                        QCoreApplication::exit((delta-shift).manhattanLength()<0.1 ? 0 : 1);
                    });
                });
                return;
            }
            if (qEnvironmentVariableIsSet("LIVEDEBUG_SMOKE_POSE_COUNT")) {
                QTimer::singleShot(500,window,[window] {
                    QVariant count;
                    QMetaObject::invokeMethod(window,"poseDrawCount",Q_RETURN_ARG(QVariant,count));
                    qInfo() << "Rendered pose objects:" << count.toInt();
                    QCoreApplication::exit(count.toInt()==qEnvironmentVariableIntValue("LIVEDEBUG_SMOKE_POSE_COUNT")
                        && !window->grabWindow().isNull() ? 0 : 1);
                });
                return;
            }
            QVariant result;
            QMetaObject::invokeMethod(window, "exercise", Q_RETURN_ARG(QVariant, result));
            qInfo() << "Project counts:" << result;
            if (qEnvironmentVariableIntValue("LIVEDEBUG_SMOKE_SOURCE") == 1) {
                QVariant excerpt;
                QMetaObject::invokeMethod(window, "exerciseSource", Q_RETURN_ARG(QVariant, excerpt));
                const bool marked = excerpt.toString().contains(QStringLiteral("▶"));
                qInfo() << "Source declaration marked:" << marked;
                if (!marked) return QCoreApplication::exit(1);
            }
            if (!result.toString().isEmpty() && qEnvironmentVariableIntValue("LIVEDEBUG_SMOKE_XY")==1) {
                QMetaObject::invokeMethod(window, "exerciseXY");
                QTimer::singleShot(400,window,[window] {
                    const bool drawn=window->property("xyDrawn").toBool();
                    qInfo() << "XY rendered:" << drawn;
                    QCoreApplication::exit(drawn && !window->grabWindow().isNull() ? 0 : 1);
                });
                return;
            }
            if (!result.toString().isEmpty() && qEnvironmentVariableIntValue("LIVEDEBUG_SMOKE_FIT")==1) {
                QVariant ok;
                QMetaObject::invokeMethod(window, "exerciseFit", Q_RETURN_ARG(QVariant, ok));
                qInfo() << "Curve fit rendered:" << ok.toBool();
                QCoreApplication::exit(ok.toBool() && !window->grabWindow().isNull() ? 0 : 1);
                return;
            }
            if (!result.toString().isEmpty() && qEnvironmentVariableIntValue("LIVEDEBUG_SMOKE_FFT")==1) {
                QMetaObject::invokeMethod(window, "exerciseSpectrum");
                QTimer::singleShot(400,window,[window] {
                    const bool drawn=window->property("spectrumDrawn").toBool();
                    qInfo() << "Spectrum rendered:" << drawn;
                    QCoreApplication::exit(drawn && !window->grabWindow().isNull() ? 0 : 1);
                });
                return;
            }
            QCoreApplication::exit(!result.toString().isEmpty() && !window->grabWindow().isNull() ? 0 : 1);
        });
    }
    return app.exec();
}
