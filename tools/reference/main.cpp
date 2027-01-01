// Plays functions of a QLC+ project tick by tick, without threads or wall-clock time.
// reference show.qxw resources/ TICKS [start:ID@TICK | from:ID:MS@TICK | stop:ID@TICK | level:ID:VALUE@TICK | gm:VALUE@TICK | gm-modes:All|Intensity:Limit|Reduce@TICK | blackout:0|1@TICK | pass-mode:UNIVERSE:MODE@0 | pass:CHANNEL:VALUE@TICK]...
// Built with -DCONSOLE, it also has the virtual console of QLC+ 4, which takes
// [press:ID@TICK | release:ID@TICK | slide:ID:VALUE@TICK | enable:ID:0or1@TICK | page:ID:NUMBER@TICK
//  | cue:ID:play|stop|next|previous|play:INDEX|select:INDEX|fade:VALUE@TICK
//  | pad:ID:move:X:Y|area:LEFT:RIGHT:TOP:BOTTOM|preset:INDEX@TICK
//  | simpledesk:set:CHANNEL:VALUE|reset:CHANNEL|universe:UNIVERSE|next:STACK|previous:STACK|stop:STACK
//               |level:STACK:VALUE|flash:STACK:0or1@TICK (without the widgets of the console)
//  | dial:ID:tap|double|halve|reset|apply|time:MS|preset:INDEX@TICK | input:UNIVERSE:CHANNEL:VALUE@TICK]... and prints the lights of controllers.
#include <algorithm>
#include <array>
#include <QRegularExpression>
#include <QGuiApplication>
#include <QFile>
#include <QDirIterator>
#include <QXmlStreamReader>
#include <cstdio>
#include <unistd.h>
#include <cstring>
#include <QRandomGenerator>
#define private public
#define protected public
#include "doc.h"
#include "mastertimer.h"
#include "universe.h"
#include "chaser.h"
#include "collection.h"
#include "chaserrunner.h"
#include "qlcinputsource.h"
#undef private
#undef protected
#include "inputoutputmap.h"
#include "sequence.h"
#include "audio.h"
#include "fixture.h"
#include "function.h"
#include "functionparent.h"
#include "qlcfixturedefcache.h"
#include "rgbscriptscache.h"
#include "qlcmodifierscache.h"
#ifdef CONSOLE
#include <QApplication>
#include <QTimer>
#include <QTreeWidget>
#define private public
#define protected public
#include "inputpatch.h"
#include "qlcinputprofile.h"
#include "qlcinputsource.h"
#include "qlcioplugin.h"
#include "virtualconsole.h"
#include "vcbutton.h"
#include "vcframe.h"
#include "vcframepageshortcut.h"
#include "vccuelist.h"
#include "vclabel.h"
#include "vcslider.h"
#include "vcmatrix.h"
#include "vcmatrixcontrol.h"
#include "rgbalgorithm.h"
#include "rgbmatrix.h"
#include "vcspeeddial.h"
#include "vcxypad.h"
#include "vcxypadarea.h"
#include "vcxypadpreset.h"
#include "ctkrangeslider.h"
#include "simpledeskengine.h"
#include "cuestack.h"
#include "efx.h"
#include "scene.h"
#include <QPushButton>
#include "vcspeeddialpreset.h"
#include "speeddial.h"
#undef private
#undef protected

static int g_tick = -1;

// A controller that is not there.
struct NoDevice : QLCIOPlugin
{
    void init() override {}
    QString name() override { return "None"; }
    int capabilities() const override { return Input; }
    QString pluginInfo() override { return {}; }
    bool openInput(quint32, quint32) override { return true; }
};

// The input profile of each universe.
static QStringList readControllers(QFile& f)
{
    QStringList profiles;
    f.seek(0);
    QXmlStreamReader x(&f);
    while (!x.atEnd() && !(x.isEndElement() && x.name() == QStringLiteral("InputOutputMap")))
    {
        x.readNext();
        if (!x.isStartElement()) continue;
        if (x.name() == QStringLiteral("Universe")) profiles.append(QString());
        if (x.name() == QStringLiteral("Input") && !profiles.isEmpty())
            profiles.last() = x.attributes().value("Profile").toString();
    }
    return profiles;
}

// QLC+ moves the widgets of relative controls in threads of their own. Here this happens with the ticks,
// so that every run is the same.
struct Turn { uchar input = 127, output = 0; double value = 0; bool moving = false; };
static QHash<QLCInputSource*, Turn> g_turns;
void QLCInputSource::run() {}
// Encoders work like in QLC+ 5. QLC+ 4 compares the value with where the widget is instead of with the value
// before.
// QLC+ sends the values for the light of a button that latches as its press and release. One that is not
// dark when it is off would be pressed twice.
void QLCInputSource::updateInputValue(uchar value)
{
    if (m_workingMode == Encoder)
    {
        if (value != m_inputValue) m_sensitivity = value < m_inputValue ? -qAbs(m_sensitivity) : qAbs(m_sensitivity);
        m_inputValue = value;
        m_outputValue = qBound(0, m_outputValue + char(m_sensitivity), 255);
        emit inputValueChanged(m_universe, m_channel, m_outputValue);
    }
    else if (m_emitExtraPressRelease)
    {
        emit inputValueChanged(m_universe, m_channel, 255);
        emit inputValueChanged(m_universe, m_channel, 0);
    }
    else m_inputValue = value;
}
static void keepTurning(VirtualConsole& console)
{
    for (VCWidget* widget : console.findChildren<VCWidget*>())
        for (const auto& source : widget->m_inputs)
        {
            if (!source || source->workingMode() != QLCInputSource::Relative) continue;
            // This is the loop of QLCInputSource::run().
            Turn& turn = g_turns[source.data()];
            const uchar output = source->m_outputValue;
            if (turn.output != output) turn.value = output;
            if (turn.input != source->m_inputValue || turn.moving)
            {
                turn.input = source->m_inputValue;
                const double move = 127 - turn.input;
                turn.moving = move != 0;
                if (move != 0)
                {
                    turn.value = qBound(0.0, turn.value - move / source->m_sensitivity, 255.0);
                    if (uchar(turn.value) != output)
                    {
                        // Sliders do not report where they are after this, so QLC+ would not move them back
                        // to where they started.
                        source->m_outputValue = uchar(turn.value);
                        emit source->inputValueChanged(source->universe(), source->channel(), uchar(turn.value));
                        turn.output = source->m_outputValue;
                        continue;
                    }
                }
            }
            turn.output = output;
        }
}
static bool g_silent = false;
// Chasers that a cue list sends to a step.
static QSet<quint32> g_cued;
// Takes the place of the one in QLC+'s engine, which would need a device.
bool InputOutputMap::sendFeedBack(quint32 universe, quint32 channel, uchar value, const QVariant& params)
{
    if (!g_silent) printf("light %d %u %u %d %d\n", g_tick, universe, channel, value, qMax(params.toInt(), 0));
    return true;
}

// The coarse and fine faders of controllers for the axes of XY pads.
static QHash<VCXYPad*, std::array<int, 4>> g_padFaders;

// QLC+ waits here until the effect of a preset has stopped, which takes a tick of the timer. QLCrs stops
// it with the next tick.
static void stopEffect(VCXYPad* pad)
{
    if (!pad->m_efx) return;
    pad->m_efx->stop(FunctionParent::master());
    pad->m_efx = NULL;
}

// The faders that pads had before they shifted a scene.
static QHash<VCXYPad*, QList<QSharedPointer<GenericFader>>> g_heldHeads;

static void releaseHeads(VCXYPad* pad)
{
    for (auto& fader : g_heldHeads.take(pad)) fader->requestDelete();
}

// Before a press on a preset. The faders that a pad already has lie below the scene that it should shift, so
// nothing would move. In QLCrs, the scene always moves, and the pad still holds everything that is not in it.
static void preparePreset(VCXYPad* pad, VCXYPadPreset* preset)
{
    stopEffect(pad);
    // At the end of the pad, the light of a fader depends on whether the mouse or a preset went there.
    const qreal last = 256 - 1.0 / 256;
    preset->m_dmxPos = QPointF(qMin(preset->m_dmxPos.x(), last), qMin(preset->m_dmxPos.y(), last));
    if (pad->m_scene) return releaseHeads(pad);
    if (preset->m_type != VCXYPadPreset::Scene) return;
    auto* scene = qobject_cast<Scene*>(pad->m_doc->function(preset->m_funcID));
    if (!scene) return;
    for (auto& fader : pad->m_fadersMap)
    {
        if (!fader) continue;
        for (const SceneValue& value : scene->values())
        {
            const Fixture* fixture = pad->m_doc->fixture(value.fxi);
            const QLCChannel* channel = fixture ? fixture->channel(value.channel) : NULL;
            if (channel && (channel->group() == QLCChannel::Pan || channel->group() == QLCChannel::Tilt))
                fader->m_channels.remove(GenericFader::channelHash(value.fxi, value.channel));
        }
        g_heldHeads[pad].append(fader);
    }
    pad->m_fadersMap.clear();
}

// Without a scene, QLC+ forgets the area until somebody changes it, and the button of an effect or scene that
// a preset for heads has stopped stays down, so its next press does nothing. In QLCrs, neither happens.
static void settlePresets(VCXYPad* pad)
{
    if (pad->m_scene) return;
    releaseHeads(pad);
    if (pad->m_efx) return;
    pad->m_area->setRangeWindow(
        QRectF(QPointF(pad->m_hRangeSlider->minimumPosition(), pad->m_vRangeSlider->minimumPosition()),
               QPointF(pad->m_hRangeSlider->maximumPosition(), pad->m_vRangeSlider->maximumPosition())));
    for (auto it = pad->m_presets.begin(); it != pad->m_presets.end(); ++it)
        if (it.value()->m_type == VCXYPadPreset::EFX || it.value()->m_type == VCXYPadPreset::Scene)
        {
            it.key()->blockSignals(true);
            static_cast<QPushButton*>(it.key())->setChecked(false);
            it.key()->blockSignals(false);
        }
}

// After its effect or scene has ended for another reason, a pad would still wait for it. QLCrs does not.
static void forgetEnded(VCXYPad* pad)
{
    const bool scene = pad->m_scene && !pad->m_scene->isRunning();
    if (pad->m_efx && !pad->m_efx->isRunning()) pad->m_efx = NULL;
    else if (!scene) return;
    if (scene)
    {
        pad->m_scene = NULL;
        for (auto& fader : pad->m_fadersMap) if (fader) fader->requestDelete();
        pad->m_fadersMap.clear();
        pad->m_area->position();
    }
    settlePresets(pad);
}

// The faders of a controller. In QLC+, a coarse one changes the fine value, so the end is out of reach,
// and it moves the other axis back to where its own fader is. In QLCrs, it does neither.
static bool movePad(VCXYPad* pad, quint32 universe, quint32 channel, int value)
{
    const quint8 ids[] = { VCXYPad::panInputSourceId, VCXYPad::panFineInputSourceId,
                           VCXYPad::tiltInputSourceId, VCXYPad::tiltFineInputSourceId };
    for (int i = 0; i < 4; i++)
    {
        const auto source = pad->inputSource(ids[i]);
        if (!source || source->universe() != universe || (source->channel() & 0xffff) != channel) continue;
        if (pad->m_efx) return false;
        auto& faders = g_padFaders[pad];
        faders[i] = value;
        pad->m_lastPos = QRect(faders[0], faders[2], faders[1], faders[3]);
        const QPointF before = pad->m_area->position(false);
        // Only the last position decides whether something is sent.
        const bool changed = pad->m_area->m_changed;
        pad->m_area->blockSignals(true);
        pad->updatePosition();
        QPointF after = pad->m_area->position(false);
        if (i < 2) after.setY(before.y()); else after.setX(before.x());
        pad->m_area->setPosition(before);
        pad->m_area->m_changed = changed;
        pad->m_area->blockSignals(false);
        pad->m_area->setPosition(after);
        return true;
    }
    return false;
}

// Does what the window of Simple Desk does, whose sliders follow the stacks.
static QHash<uint, int> g_levels;
static void moveStack(SimpleDeskEngine& desk, uint id, int level)
{
    const int before = std::exchange(g_levels[id], level);
    if (before == level) return;
    // The desk is locked while it reports a start or an end.
    CueStack* stack = desk.m_cueStacks.value(id);
    if (level == 0 && stack->isRunning()) stack->stop();
    if (before == 0 && !stack->isRunning()) stack->nextCue();
    stack->adjustIntensity(level / 255.0);
}
static void useDesk(SimpleDeskEngine& desk, const QStringList& c)
{
    const uint id = c[2].toUInt();
    if (c[1] == "set") desk.setValue(id, c[3].toInt());
    else if (c[1] == "reset") desk.resetChannel(id);
    else if (c[1] == "universe") desk.resetUniverse(id);
    else if (c[1] == "next") desk.cueStack(id)->nextCue();
    else if (c[1] == "previous") desk.cueStack(id)->previousCue();
    else if (c[1] == "stop") desk.cueStack(id)->stop();
    else if (c[1] == "level") moveStack(desk, id, c[3].toInt());
    else if (c[1] == "flash") desk.cueStack(id)->setFlashing(c[3] == "1");
}

static void operate(VirtualConsole& console, InputOutputMap* map, const QStringList& c)
{
    if (c[0] == "input")
    {
        const quint32 universe = c[1].toUInt(), channel = c[2].toUInt();
        // Then it is for the output alone.
        if (Universe* u = map->universes().value(universe); u && u->passthrough())
        {
            u->slotInputValueChanged(universe, channel, c[3].toInt(), QString());
            return;
        }
        // Before the first change, a dial would send 0 instead of the time that it shows. QLCrs does not.
        for (VCSpeedDial* dial : console.findChildren<VCSpeedDial*>())
            if (dial->m_currentFactor > 0) dial->m_factoredValue = dial->m_dial->value() * dial->m_currentFactor;
            else dial->m_factoredValue = dial->m_dial->value() / -dial->m_currentFactor;
        for (VCCueList* cues : console.findChildren<VCCueList*>())
            for (const auto& source : cues->m_inputs)
                if (cues->acceptsInput() && source && source->universe() == universe && (source->channel() & 0xffff) == channel)
                    g_cued.insert(cues->chaserID());
        QList<VCXYPad*> moved;
        for (VCXYPad* pad : console.findChildren<VCXYPad*>())
        {
            if (!pad->acceptsInput()) continue;
            if (movePad(pad, universe, channel, c[3].toInt())) moved.append(pad);
            // Letting go of a button presses the preset again. In QLCrs, it does not.
            for (auto it = pad->m_presets.cbegin(); it != pad->m_presets.cend(); ++it)
            {
                const auto& source = it.value()->m_inputSource;
                if (!source || source->universe() != universe || (source->channel() & 0xffff) != channel) continue;
                if (c[3] == "0") moved.append(pad); else preparePreset(pad, it.value());
            }
        }
        for (VCXYPad* pad : moved) pad->setAttribute(Qt::WA_Disabled, true);
        emit map->inputValueChanged(universe, channel, uchar(c[3].toUInt()));
        for (VCXYPad* pad : moved) pad->setAttribute(Qt::WA_Disabled, false);
        for (VCXYPad* pad : console.findChildren<VCXYPad*>()) settlePresets(pad);
        // QLC+ ignores the value that a slider had before. QLCrs takes it.
        for (VCSlider* slider : console.findChildren<VCSlider*>())
        {
            const auto source = slider->inputSource();
            if (slider->sliderMode() == VCSlider::Playback && slider->acceptsInput() && !slider->catchValues() && source &&
                source->universe() == universe && (source->channel() & 0xffff) == channel)
                slider->m_playbackChangeCounter = 5;
        }
        for (VCSpeedDial* dial : console.findChildren<VCSpeedDial*>())
            if (dial->m_updateTimer->isActive()) { dial->m_updateTimer->stop(); dial->slotUpdate(); }
        return;
    }
    VCWidget* widget = console.widget(c[1].toUInt());
    if (auto* frame = qobject_cast<VCFrame*>(widget))
    {
        if (!frame->isEnabled()) return;
        if (c[0] == "enable")
        {
            // QLC+ also enables what is on the other pages, so controllers reach it. QLCrs does not.
            g_silent = true;
            frame->setDisableState(c[2] == "0");
            for (VCFrame* paged : console.findChildren<VCFrame*>())
                for (auto it = paged->m_pagesMap.cbegin(); it != paged->m_pagesMap.cend(); ++it)
                    if (it.value() != paged->m_currentPage) it.key()->setEnabled(false);
            // It also forgets the submasters in the frame until they are moved. QLCrs does not.
            if (c[2] != "0")
            {
                frame->updateSubmasterValue();
                for (VCFrame* inner : frame->findChildren<VCFrame*>()) inner->updateSubmasterValue();
            }
            g_silent = false;
            frame->updateFeedback();
        }
        else
        {
            // Opening the page that is open already rounds where the sliders with relative controls are. In
            // QLCrs, nothing happens.
            QList<std::pair<QLCInputSource*, uchar>> outputs;
            if (c[2].toInt() == frame->currentPage())
                for (VCSlider* slider : frame->findChildren<VCSlider*>())
                    if (const auto source = slider->inputSource())
                        outputs.append({source.data(), source->m_outputValue});
            frame->slotSetPage(c[2].toInt());
            for (const auto& [source, output] : outputs) source->m_outputValue = output;
            // The page buttons of a frame that is off keep the light of the page before in QLC+.
            if (frame->isDisabled())
            {
                frame->m_disableState = false;
                for (const VCFramePageShortcut* shortcut : frame->m_pageShortcuts)
                    if (const auto& source = shortcut->m_inputSource; source && source->isValid())
                        frame->sendFeedback(source->feedbackValue(shortcut->m_page == frame->currentPage()
                                                ? QLCInputFeedback::UpperValue : QLCInputFeedback::LowerValue), source);
                frame->m_disableState = true;
            }
        }
        return;
    }
    // A button in a frame that was turned off while it was held stays down. QLCrs lets it go.
    if (!widget || (c[0] != "release" && !widget->acceptsInput())) return;
    if (auto* button = qobject_cast<VCButton*>(widget))
    {
        if (c[0] == "press") button->pressFunction(); else button->releaseFunction();
    }
    else if (auto* pad = qobject_cast<VCXYPad*>(widget))
    {
        if (c[2] == "move") pad->m_area->setPosition(QPointF(c[3].toDouble(), c[4].toDouble()));
        else if (c[2] == "area")
        {
            pad->m_hRangeSlider->setPositions(c[3].toInt(), c[4].toInt());
            pad->m_vRangeSlider->setPositions(c[5].toInt(), c[6].toInt());
            pad->slotRangeValueChanged();
        }
        else
        {
            VCXYPadPreset* preset = pad->presets().at(c[3].toInt());
            preparePreset(pad, preset);
            static_cast<QPushButton*>(pad->m_presets.key(preset))->click();
            settlePresets(pad);
        }
    }
    else if (auto* dial = qobject_cast<VCSpeedDial*>(widget))
    {
        if (c[2] == "tap") dial->tap();
        else if (c[2] == "double") dial->slotMult();
        else if (c[2] == "halve") dial->slotDiv();
        else if (c[2] == "reset") dial->slotMultDivReset();
        // Before the first change, QLC+ would send 0 instead of the time that the dial shows. QLCrs does not.
        else if (c[2] == "apply") dial->slotMultDivChanged();
        else
        {
            const int time = c[2] == "time" ? c[3].toInt() : dial->presets().at(c[3].toInt())->m_value;
            if (time == int(Function::infiniteSpeed())) dial->m_dial->toggleInfinite();
            else dial->m_dial->setValue(time, true);
        }
        // Otherwise the lights of the presets would wait for a timer.
        dial->m_updateTimer->stop();
        dial->slotUpdate();
    }
    else if (auto* cues = qobject_cast<VCCueList*>(widget))
    {
        Chaser* chaser = cues->chaser();
        // At the tick after its last step, a chaser would ignore that it is started. QLCrs starts it.
        if (chaser && chaser->isRunning() && chaser->stopped())
        {
            chaser->postRun(chaser->doc()->masterTimer(), map->universes());
            chaser->doc()->masterTimer()->m_functionList.removeAll(chaser);
        }
        g_cued.insert(cues->chaserID());
        if (c[2] == "play" && c.size() > 3) cues->playCueAtIndex(c[3].toInt());
        else if (c[2] == "play") cues->slotPlayback();
        else if (c[2] == "stop") cues->slotStop();
        else if (c[2] == "next") cues->slotNextCue();
        else if (c[2] == "previous") cues->slotPreviousCue();
        else if (c[2] == "select") cues->m_tree->setCurrentItem(cues->m_tree->topLevelItem(c[3].toInt()));
        else if (cues->sideFaderMode() != VCCueList::None) cues->m_sideFader->setValue(c[3].toInt());
    }
    else if (auto* own = qobject_cast<VCMatrix*>(widget))
    {
        if (c[0] == "slide") own->slotSetSliderValue(c[2].toInt());
        else if (c[2] == "colour")
        {
            const QRgb colour = QColor(c[4]).rgb();
            switch (c[3].toInt())
            {
                case 0: own->slotColor1Changed(colour); break;
                case 1: own->slotColor2Changed(colour); break;
                case 2: own->slotColor3Changed(colour); break;
                case 3: own->slotColor4Changed(colour); break;
                default: own->slotColor5Changed(colour);
            }
        }
        else
        {
            // Pictures do nothing, and neither do animations whose script is missing. QLCrs leaves them out.
            const QStringList known = RGBAlgorithm::algorithms(own->m_doc);
            QList<VCMatrixControl*> controls;
            for (VCMatrixControl* control : own->customControls())
                if (control->m_type != VCMatrixControl::Image
                    && (control->m_type != VCMatrixControl::Animation || known.contains(control->m_resource)))
                    controls.append(control);
            QWidget* part = own->getWidget(controls.at(c[3].toInt()));
            if (c[2] == "press") qobject_cast<QPushButton*>(part)->click();
            else qobject_cast<KnobWidget*>(part)->setValue(c[4].toInt());
        }
    }
    else if (auto* slider = qobject_cast<VCSlider*>(widget))
    {
        // What a controller does, see VCSlider::slotInputValueChanged, but in the slider's own range.
        if (slider->m_monitorEnabled && !slider->m_isOverriding)
        {
            slider->m_isOverriding = true;
            slider->updateOverrideFeedback(true);
        }
        const int value = qBound(slider->m_slider->minimum(), c[2].toInt(), slider->m_slider->maximum());
        slider->setSliderValue(uchar(value), false, true);
        // QLC+ ignores the value that the slider had before. QLCrs takes it.
        if (slider->sliderMode() == VCSlider::Playback) slider->m_playbackChangeCounter = 5;
        slider->updateFeedback();
    }
}
#endif

// Virtual clock: QLC+ reads the wall clock for beats and step timing. It must follow the ticks instead.
#include <time.h>
static long long g_ns = 1000000000LL;
extern "C" int clock_gettime(clockid_t, struct timespec* t) noexcept
{
    t->tv_sec = g_ns / 1000000000LL; t->tv_nsec = g_ns % 1000000000LL; return 0;
}

// What the universe does with its input: 1 is HTP, which is all that QLC+ 4 has, 2 is LTP, and 3 is overwrite.
template <class U> void setPassthrough(U* u, int mode)
{
    if constexpr (requires { typename U::PassthroughMode; }) u->setPassthroughMode(typename U::PassthroughMode(mode));
    else u->setPassthrough(mode);
}

// QLC+ 4.14 has no elapsed time argument.
template <class U> void process(U* u, uint ms)
{
    if constexpr (requires { u->processFaders(ms); }) u->processFaders(ms); else u->processFaders();
}

// The music of a project is not there, and QLC+ 4 crashes when a function without its file ends. This
// takes the place of the function in the library.
void Audio::slotEndOfStream() {}

#ifdef CONSOLE
// QLC+ stops a matrix that something else has started when a submaster moves or its frame is enabled, because
// the fader of the widget is at 0. QLCrs does not.
void VCMatrix::adjustIntensity(qreal value)
{
    VCWidget::adjustIntensity(value);
    if (m_slider->value() > 0) slotSliderMoved(m_slider->value());
}
#endif

int main(int argc, char** argv)
{
#ifdef CONSOLE
    QApplication app(argc, argv);
#else
    QGuiApplication app(argc, argv);
#endif
    qInstallMessageHandler([](QtMsgType t, const QMessageLogContext&, const QString& m) {
        if (t >= QtWarningMsg) fprintf(stderr, "%s\n", qPrintable(m)); });
    { const QRandomGenerator seeded(1); memcpy(static_cast<void*>(QRandomGenerator::global()), &seeded, sizeof seeded); }
    const QStringList a = app.arguments();
    Doc doc(nullptr);
    const QDir resources(a[2]);
    QDirIterator it(resources.filePath("fixtures"), {"*.qxf"}, QDir::Files, QDirIterator::Subdirectories);
    while (it.hasNext()) doc.fixtureDefCache()->loadQXF(it.next());
    doc.rgbScriptsCache()->load(QDir(resources.filePath("rgbscripts")));
    doc.modifiersCache()->load(QDir(resources.filePath("modifierstemplates")), true);
    QFile f(a[1]);
    f.open(QIODevice::ReadOnly);
    // Pictures are found from there.
    doc.setWorkspacePath(QFileInfo(f).absolutePath());
    QXmlStreamReader x(&f);
    x.readNextStartElement();
    while (x.readNextStartElement())
        if (x.name() == QStringLiteral("Engine")) doc.loadXML(x, false); else x.skipCurrentElement();
    // QLC+ 4.14 writes sequence values for channels that a fixture does not have to the addresses
    // after it. Newer versions ignore them, so they are removed here.
    for (Function* fn : doc.functions())
    {
        Sequence* sequence = qobject_cast<Sequence*>(fn);
        for (int i = 0; sequence && i < sequence->stepsCount(); i++)
        {
            ChaserStep step = sequence->steps().at(i);
            QMutableListIterator<SceneValue> value(step.values);
            while (value.hasNext())
            {
                const Fixture* fixture = doc.fixture(value.next().fxi);
                if (!fixture || value.value().channel >= fixture->channels()) value.remove();
            }
            sequence->replaceStep(step, i);
        }
    }
#ifdef CONSOLE
    // The profiles count for lights and encoders, and QLC+ only knows them with a device.
    const QStringList controllers = readControllers(f);
    InputOutputMap* map = doc.inputOutputMap();
    map->loadProfiles(QDir(resources.filePath("inputprofiles"), "*.qxi"));
    static NoDevice noDevice;
    while (map->universesCount() < quint32(controllers.size())) map->addUniverse();
    for (int universe = 0; universe < controllers.size(); universe++)
        if (QLCInputProfile* profile = map->profile(controllers[universe]))
            map->universes().at(universe)->setInputPatch(&noDevice, 0, profile);
    VirtualConsole console(nullptr, &doc);
    const bool usesDesk = a.mid(4).filter(QRegularExpression("^simpledesk:")).size() > 0;
    SimpleDeskEngine desk(&doc);
    QObject::connect(&desk, &SimpleDeskEngine::cueStackStarted, [&](uint id) { if (g_levels[id] == 0) moveStack(desk, id, 255); });
    QObject::connect(&desk, &SimpleDeskEngine::cueStackStopped, [&](uint id) { moveStack(desk, id, 0); });
    f.seek(0);
    x.setDevice(&f);
    x.readNextStartElement();
    while (x.readNextStartElement())
        if (x.name() == QStringLiteral("VirtualConsole") && !usesDesk) console.loadXML(x);
        else if (x.name() == QStringLiteral("SimpleDesk"))
        {
            while (x.readNextStartElement())
                if (x.name() == QStringLiteral("Engine")) desk.loadXML(x); else x.skipCurrentElement();
        }
        else x.skipCurrentElement();
    console.postLoad();
    // QLCrs does not have the others yet.
    for (VCWidget* widget : console.findChildren<VCWidget*>())
        if (!qobject_cast<VCFrame*>(widget) && !qobject_cast<VCButton*>(widget) &&
            !qobject_cast<VCSlider*>(widget) && !qobject_cast<VCSpeedDial*>(widget) &&
            !qobject_cast<VCCueList*>(widget) && !qobject_cast<VCLabel*>(widget) && !qobject_cast<VCXYPad*>(widget) &&
            !qobject_cast<VCMatrix*>(widget))
        {
            console.m_widgetsMap.remove(console.m_widgetsMap.key(widget));
            for (VCFrame* frame : console.findChildren<VCFrame*>()) frame->m_pagesMap.remove(widget);
            delete widget;
        }
    // Until its timer fires, a cue list ignores the steps of its chaser.
    for (VCCueList* cues : console.findChildren<VCCueList*>())
        if (cues->m_updateTimer->isActive()) { cues->m_updateTimer->stop(); cues->slotUpdateStepList(); }
    // QLCrs does not start functions with the show yet.
    doc.setStartupFunction(Function::invalidId());
    for (VCWidget* widget : console.findChildren<VCWidget*>())
    {
        // Files can lack the page in the channel, and then the widget ignores its controller.
        for (const auto& source : widget->m_inputs)
            if (source && widget->page() && source->m_channel < 0x10000) source->m_channel |= quint32(widget->page()) << 16;
        // The limits of a level slider that became a submaster still count, though they cannot be seen.
        auto* slider = qobject_cast<VCSlider*>(widget);
        if (slider && slider->sliderMode() == VCSlider::Submaster) { slider->setLevelLowLimit(0); slider->setLevelHighLimit(255); }
        // A slider that had a function before still moves with it, though it does something else now.
        if (slider && slider->sliderMode() != VCSlider::Playback) slider->setPlaybackFunction(Function::invalidId());
    }
    doc.setMode(Doc::Operate);
    // A slider that follows its channels would hold them at its saved value. QLCrs lets it follow.
    for (VCSlider* slider : console.findChildren<VCSlider*>())
        if (slider->m_monitorEnabled) slider->m_levelValueChanged = false;
#endif
    MasterTimer* timer = doc.masterTimer();
    // The beats of input devices and of music are missing here, so every project gets a steady beat.
    doc.inputOutputMap()->setBeatGeneratorType(InputOutputMap::Internal);
    // The devices are not loaded, so the speed of the beat has to be read here.
    f.seek(0);
    static const QRegularExpression beats("<BeatGenerator BeatType=\"(?!Disabled)\\w+\" BPM=\"(\\d+)\"");
    if (const int bpm = beats.match(QString::fromUtf8(f.readAll())).captured(1).toInt())
        doc.inputOutputMap()->setBpmNumber(bpm);
    const auto universes = doc.inputOutputMap()->universes();
    // Universe threads would process the faders a second time, at random moments. Keep them asleep.
    for (Universe* u : universes) QObject::disconnect(timer, nullptr, u, nullptr);
    for (int tick = 0; tick < a[3].toInt(); tick++)
    {
#ifdef CONSOLE
        g_tick = tick;
#endif
        for (const QString& s : a.mid(4))
        {
            const QStringList p = s.split('@');
            if (p[1].toInt() != tick) continue;
            const QStringList c = p[0].split(':');
            if (c[0] == "gm-modes")
            {
                doc.inputOutputMap()->setGrandMasterChannelMode(GrandMaster::stringToChannelMode(c[1]));
                doc.inputOutputMap()->setGrandMasterValueMode(GrandMaster::stringToValueMode(c[2]));
                continue;
            }
            if (c[0] == "blackout") { doc.inputOutputMap()->setBlackout(c[1].toInt()); continue; }
            if (c[0] == "pass-mode")
            {
                if (c[1].toInt() < universes.size()) setPassthrough(universes.at(c[1].toInt()), c[2].toInt());
                continue;
            }
            if (c[0] == "pass") { universes.first()->slotInputValueChanged(0, c[1].toUInt(), uchar(c[2].toInt()), QString()); continue; }
            if (c[0] == "gm") { doc.inputOutputMap()->setGrandMasterValue(c[1].toInt()); continue; }
#ifdef CONSOLE
            if (c[0] == "simpledesk") { useDesk(desk, c); continue; }
            if (c[0] != "start" && c[0] != "from" && c[0] != "stop" && c[0] != "level") { operate(console, doc.inputOutputMap(), c); continue; }
#endif
            Function* fn = doc.function(c[1].toUInt());
            if (c[0] == "level") { fn->requestAttributeOverride(Function::Intensity, c[2].toDouble()); continue; }
            if (c[0] == "start") fn->start(timer, FunctionParent::master());
            else if (c[0] == "from") fn->start(timer, FunctionParent::master(), c[2].toUInt());
            else fn->stop(FunctionParent::master());
        }
#ifdef CONSOLE
        // Otherwise the lights would wait for a timer.
        for (VCMatrix* own : console.findChildren<VCMatrix*>())
            if (own->m_updateTimer->isActive()) { own->m_updateTimer->stop(); own->slotUpdate(); }
        // A button makes a chaser start at its first step even if it runs backwards, one tick early,
        // and without the level of the button in that step. It also starts a chaser that runs already
        // again. QLCrs treats all starts the same.
        for (Function* fn : doc.functions())
        {
            // What was paused when it is stopped would never fade out. In QLCrs, it does.
            if (fn->type() == Function::SceneType && fn->stopped() && fn->isPaused()) fn->setPause(false);
            auto* chaser = qobject_cast<Chaser*>(fn);
            if (!chaser) continue;
            const auto hold = [&](bool on) {
                for (const ChaserStep& step : chaser->steps())
                    for (Universe* u : universes)
                        for (auto& fader : u->m_faders)
                            if (fader->m_fadeOut && fader->parentFunctionID() == step.fid) fader->setPaused(on);
            };
            const auto goOn = [&] {
                // A chaser inside would only let its steps go on in the next tick, but it stops now.
                for (ChaserRunnerStep* step : chaser->m_runner->m_runnerSteps)
                    if (auto* inner = qobject_cast<Chaser*>(step->m_function); inner && inner->m_runner)
                        inner->m_runner->setPause(false, universes);
            };
            if (chaser->stopped() && chaser->isPaused()) { hold(false); if (chaser->m_runner) goOn(); }
            ChaserAction& startup = chaser->m_startupAction;
            if (startup.m_action == ChaserPauseRequest && chaser->m_runner)
            {
                // A pause gives the next steps the level that the first one had. QLCrs does not.
                ChaserAction& pending = chaser->m_runner->m_pendingAction;
                startup.m_masterIntensity = pending.m_masterIntensity;
                startup.m_stepIntensity = pending.m_stepIntensity;
                // It also only holds the step before, not the others that still fade out.
                hold(startup.m_fadeMode);
                // QLC+ loses the cue that was chosen during the pause. QLCrs goes on with it.
                if (!chaser->isPaused() && pending.m_action == ChaserSetStepIndex)
                {
                    startup.m_action = ChaserNoAction;
                    chaser->m_runner->setPause(false, universes);
                    goOn();
                }
            }
            // A chaser that something else starts would get the level of the side fader.
            if (!chaser->m_runner && startup.m_action == ChaserNoAction)
            {
                startup.m_masterIntensity = chaser->getAttributeValue(Function::Intensity);
                startup.m_stepIntensity = 1;
            }
            ChaserAction& action = chaser->m_runner ? chaser->m_runner->m_pendingAction : chaser->m_startupAction;
            if (action.m_action != ChaserSetStepIndex) { g_cued.remove(chaser->id()); continue; }
            if (g_cued.contains(chaser->id())) continue;
            action.m_action = ChaserNoAction;
            action.m_masterIntensity = chaser->getAttributeValue(Function::Intensity);
            action.m_stepIntensity = 1;
        }
#endif
        g_ns += 20000000LL;
#ifdef CONSOLE
        // A new speed makes a cue list forget which cue is selected. In QLCrs, it does not.
        for (VCCueList* cues : console.findChildren<VCCueList*>())
            if (cues->m_updateTimer->isActive())
            {
                const int selected = cues->m_tree->indexOfTopLevelItem(cues->m_tree->currentItem());
                cues->m_updateTimer->stop();
                cues->slotUpdateStepList();
                if (selected >= 0) cues->m_tree->setCurrentItem(cues->m_tree->topLevelItem(selected));
            }
#endif
#ifdef CONSOLE
        // A slider that is out of reach has to be caught again. QLC+ notices it when the window hides the
        // slider, and there is no window here.
        for (VCSlider* slider : console.findChildren<VCSlider*>())
            if (!slider->isEnabled()) slider->m_lastInputValue = -1;
        if ((tick + 1) * 20 / 50 > tick * 20 / 50) keepTurning(console);
#endif
        timer->timerTick();
#ifdef CONSOLE
        for (VCXYPad* pad : console.findChildren<VCXYPad*>()) forgetEnded(pad);
#endif
        // A function that a chaser starts twice in a row loses the level of its chaser. In QLCrs, it keeps it.
        // All of them are found first, because QLC+ gives the same ids out again.
        QList<QPair<Chaser*, ChaserRunnerStep*>> lost;
        for (Function* fn : timer->m_functionList)
        {
            auto* chaser = qobject_cast<Chaser*>(fn);
            if (!chaser || !chaser->m_runner) continue;
            for (ChaserRunnerStep* step : chaser->m_runner->m_runnerSteps)
                if (step->m_function && step->m_function->isRunning() &&
                    !step->m_function->m_overrideMap.contains(step->m_intensityOverrideId))
                    lost.append({chaser, step});
        }
        // If several chasers play one function, the level of the step that started last counts.
        std::stable_sort(lost.begin(), lost.end(),
                         [](const auto& a, const auto& b) { return a.second->m_elapsed > b.second->m_elapsed; });
        for (const auto& [chaser, step] : lost)
        {
            const qreal level = chaser->getAttributeValue(Function::Intensity);
            // A crossfader can hold the step below that.
            const qreal part = chaser->m_runner->m_pendingAction.m_stepIntensity;
            auto* scene = qobject_cast<Scene*>(step->m_function);
            step->m_intensityOverrideId =
                step->m_function->requestAttributeOverride(Function::Intensity, scene ? part : level * part);
            if (scene) step->m_pIntensityOverrideId = scene->requestAttributeOverride(Scene::ParentIntensity, level);
        }
        // The same goes for what a collection plays.
        for (Function* fn : timer->m_functionList)
        {
            auto* collection = qobject_cast<Collection*>(fn);
            if (!collection) continue;
            for (int i = 0; i < collection->m_intensityOverrideIds.count(); i++)
            {
                Function* played = doc.function(collection->m_functions.at(i));
                int& id = collection->m_intensityOverrideIds[i];
                if (played && played->isRunning() && !played->m_overrideMap.contains(id))
                    id = played->requestAttributeOverride(
                        Function::Intensity, collection->getAttributeValue(Function::Intensity));
            }
        }
        // QLC+ keeps the level of a sequence on its scene after the sequence has ended, so the scene
        // stays dimmed when something else starts it. QLCrs does not copy that.
        QSet<quint32> held;
#ifdef CONSOLE
        // Widgets keep the level of a function, also while it does not run.
        for (VCWidget* widget : console.findChildren<VCWidget*>())
        {
            if (widget->m_intensityOverrideId == Function::invalidAttributeId()) continue;
            if (const auto* button = qobject_cast<VCButton*>(widget)) held.insert(button->function());
            if (const auto* slider = qobject_cast<VCSlider*>(widget)) held.insert(slider->playbackFunction());
        }
#endif
        for (Function* fn : doc.functions())
            if (fn->type() == Function::SceneType && !fn->isRunning() && fn->stopped() && !fn->flashing() && !held.contains(fn->id()))
                fn->resetAttributes();
        QCoreApplication::processEvents();
        for (Universe* u : universes)
        {
            process(u, MasterTimer::tick());
            QByteArray v = *u->postGMValues();
            // QLC+ leaves out the curves of latest-value channels in a blackout, so inverted ones jump.
            // QLCrs does not.
            if (doc.inputOutputMap()->blackout())
                for (int i = 0; i < v.size(); i++)
                {
                    // Without the input that the universe passes on, which a blackout keeps in.
                    uchar own = u->preGMValue(i);
                    if (own) own = u->applyGM(i, own);
                    v[i] = (u->m_channelsMask->at(i) & Universe::HTP) ? 0 : u->applyModifiers(i, own);
                }
            int n = v.size(); while (n > 0 && v[n - 1] == 0) n--;
            if (n) printf("%d %d %s\n", tick, u->id(), v.left(n).toHex(' ').constData());
        }
    }
    puts("end");
    fflush(stdout);
    _exit(0);
}
