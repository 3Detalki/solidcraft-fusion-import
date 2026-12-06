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
        options = app.importManager.createFusionArchiveImportOptions(str(source))
        document = app.importManager.importToNewDocument(options)
        if not document:
            raise RuntimeError('Fusion did not open the local archive.')
        design = adsk.fusion.Design.cast(document.products.itemByProductType('DesignProductType'))
        if not design:
            raise RuntimeError('The archive holds no design.')
        spec = importlib.util.spec_from_file_location('fusion_capture_api', home / 'capture_api.py')
        api = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(api)
        # First capture is read-only: no 4,000-step recomputation and no marker changes.
        api.ROLLBACK_FOR_EDGES = False
        api.MEASURE_EACH_STEP = False
        data = api.describe_design(design, document.dataFile, [source.stem])
        data['name'] = source.stem
        data['capture'] = {'source': str(source), 'consumed_selections_rolled_back': False,
                           'per_step_measurements': False, 'source_saved': False}
        data['root_component_token'] = token(design.rootComponent)
        data['component_records'] = []
        for component in design.allComponents:
            data['component_records'].append({
                'name': component.name, 'token': token(component),
                'bodies': [{'name': b.name, 'token': token(b), 'solid': b.isSolid,
                            'volume_mm3': b.volume * 1000.0} for b in component.bRepBodies],
            })
        progress = ui.createProgressDialog()
        progress.isCancelButtonShown = True
        progress.show('Capture feature identities', '%v / %m', 0, max(1, design.timeline.count), 1)
        for index, rec in enumerate(data['timeline']):
            if progress.wasCancelled:
                raise RuntimeError('Capture cancelled. Source was not saved.')
            entity = design.timeline.item(index).entity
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
        ui.messageBox('History captured:\n' + str(destination) + '\nThis capture is not yet a verified editable SolidCraft model.')
    except Exception:
        ui.messageBox('History capture failed:\n' + traceback.format_exc())
    finally:
        if progress:
            progress.hide()
        if document:
            document.close(False)
