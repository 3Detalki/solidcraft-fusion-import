"""Read a local F3D through Fusion's public API; never save the source document."""
import importlib.util
import json
from pathlib import Path
import time
import traceback
import uuid

import adsk.core
import adsk.fusion


def token(obj):
    try:
        return obj.entityToken
    except Exception:
        return None


def run(context):
    app = adsk.core.Application.get()
    ui = app.userInterface
    document = None
    progress = None
    out = None
    try:
        home = Path(__file__).resolve().parent
        request_path = home / 'request.json'
        request = json.loads(request_path.read_text(encoding='utf-8')) if request_path.exists() else {}
        source = request.get('source')
        if not source:
            dialog = ui.createFileDialog()
            dialog.title = 'Capture editable Fusion history'
            dialog.filter = 'Fusion archive (*.f3d)'
            if dialog.showOpen() != adsk.core.DialogResults.DialogOK:
                return
            source = dialog.filename
        source = Path(source)
        base = Path(request.get('out') or str(source.parent / (source.stem + '-history')))
        out = base / (time.strftime('%Y%m%d-%H%M%S') + '-' + uuid.uuid4().hex[:8])
        out.mkdir(parents=True, exist_ok=False)
        def status(stage):
            (out / 'status.json').write_text(json.dumps({'stage': stage}), encoding='utf-8')
        status('opening_archive')
        options = app.importManager.createFusionArchiveImportOptions(str(source))
        document = app.importManager.importToNewDocument(options)
        if not document:
            raise RuntimeError('Fusion did not open the local archive.')
        design = adsk.fusion.Design.cast(document.products.itemByProductType('DesignProductType'))
        if not design:
            raise RuntimeError('The archive holds no design.')
        status('reading_history')
        spec = importlib.util.spec_from_file_location('fusion_capture_api', home / 'capture_api.py')
        api = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(api)
        scopes = set(request.get('components') or [])
        rollback = bool(request.get('rollback_edges', False))
        api.ROLLBACK_FOR_EDGES = rollback
        api.MEASURE_EACH_STEP = False
        original_describe = api.describe_feature
        if scopes:
            def scoped_describe(entity, index=None):
                parent = api.get(entity, 'parentComponent')
                parent_name = api.get(parent, 'name')
                if parent_name not in scopes:
                    return {'entity': type(entity).__name__, 'name': api.get(entity, 'name'),
                            'capture_skipped': 'outside requested component scope'}
                return original_describe(entity, index)
            api.describe_feature = scoped_describe
        original_marker = design.timeline.markerPosition
        try:
            data = api.describe_design(design, document.dataFile, [source.stem])
        finally:
            design.timeline.markerPosition = original_marker
        original_count = len(data['timeline'])
        data['timeline'] = [r for r in data['timeline'] if not r.get('capture_skipped')]
        data['name'] = source.stem
        data['capture'] = {'source': str(source), 'consumed_selections_rolled_back': rollback,
                           'per_step_measurements': False, 'source_saved': False,
                           'components': sorted(scopes), 'complete_timeline': not bool(scopes),
                           'source_timeline_count': original_count,
                           'captured_timeline_count': len(data['timeline'])}
        data['root_component_token'] = token(design.rootComponent)
        status('reading_components')
        data['component_records'] = []
        for component in design.allComponents:
            data['component_records'].append({
                'name': component.name, 'token': token(component),
                'bodies': [{'name': b.name, 'token': token(b), 'solid': b.isSolid,
                            'volume_mm3': b.volume * 1000.0} for b in component.bRepBodies],
            })
        progress = ui.createProgressDialog()
        progress.isCancelButtonShown = True
        progress.show('Capture feature identities', '%v / %m', 0, max(1, len(data['timeline'])), 1)
        for index, rec in enumerate(data['timeline']):
            if progress.wasCancelled:
                raise RuntimeError('Capture cancelled. Source was not saved.')
            source_index = rec.get('index', index)
            entity = design.timeline.item(source_index).entity
            rec['token'] = token(entity)
            try:
                rec['component_token'] = token(entity.parentComponent)
                rec['component_name'] = entity.parentComponent.name
            except Exception:
                rec['component_token'] = None
            progress.progressValue = index + 1
        data['reference'] = api.measure(design)
        destination = out / 'history.json'
        destination.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding='utf-8')
        status('complete')
        ui.messageBox('History captured:\n' + str(destination) + '\nThis capture is not yet a verified editable SolidCraft model.')
    except Exception:
        error = traceback.format_exc()
        if out:
            (out / 'capture-error.txt').write_text(error, encoding='utf-8')
        ui.messageBox('History capture failed:\n' + error)
    finally:
        if progress:
            progress.hide()
        if document:
            document.close(False)
