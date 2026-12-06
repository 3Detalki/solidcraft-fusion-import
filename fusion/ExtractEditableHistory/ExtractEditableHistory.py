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


def owner(api, entity):
    # ConstructionPlane exposes component rather than parentComponent.
    return api.get(entity, 'parentComponent', 'component')


def selection(api, entity):
    if entity is None:
        return None
    result = {'entity': type(entity).__name__, 'name': api.get(entity, 'name'),
              'token': token(entity)}
    timeline = api.get(entity, 'timelineObject')
    if timeline is not None:
        result['timeline_index'] = api.get(timeline, 'index')
    component = owner(api, entity)
    if component is not None:
        result['component_name'] = api.get(component, 'name')
        result['component_token'] = token(component)
    context = api.get(entity, 'assemblyContext')
    if context is not None:
        result['assembly_path'] = api.get(context, 'fullPathName')
    geometry = api.get(entity, 'geometry')
    if geometry is not None:
        result['geometry_type'] = type(geometry).__name__
        for attr in ('origin', 'normal', 'direction'):
            value = api.get(geometry, attr)
            if value is not None:
                factor = 10.0 if attr == 'origin' else 1.0
                result[attr + ('_mm' if attr == 'origin' else '')] = [
                    value.x * factor, value.y * factor, value.z * factor]
    return result


def construction_inputs(api, entity):
    kind = type(entity).__name__
    if kind not in ('RectangularPatternFeature', 'MirrorFeature', 'ConstructionPlane'):
        return None
    result = {'entity': kind}
    component = owner(api, entity)
    if component is not None:
        bodies = api.get(component, 'bRepBodies')
        if bodies is not None:
            result['input_component_body_count'] = api.get(bodies, 'count')
    if kind == 'ConstructionPlane':
        result['plane'] = selection(api, entity)
        result['transform_internal_cm'] = api.matrix_of(entity, 'transform')
        definition = api.get(entity, 'definition')
        if definition is not None:
            result['definition_type'] = type(definition).__name__
            result['definition_probe'] = api.probe(definition)
        return result
    inputs = api.get(entity, 'inputEntities')
    result['inputs_readable'] = inputs is not None
    result['inputs'] = [selection(api, item) for item in api.as_items(inputs)] if inputs is not None else []
    if kind == 'MirrorFeature':
        result['mirror_plane'] = selection(api, api.get(entity, 'mirrorPlane'))
        result['combine'] = api.get(entity, 'isCombine')
        result['stitch_tolerance'] = api.expr_of(entity, 'stitchTolerance')
    else:
        for attr in ('quantityOne', 'quantityTwo'):
            parameter = api.get(entity, attr)
            result[attr] = {'expression': api.get(parameter, 'expression'),
                            'value': api.get(parameter, 'value'), 'unit': api.get(parameter, 'unit')}
        for attr in ('distanceOne', 'distanceTwo'):
            result[attr] = api.expr_of(entity, attr)
        for attr in ('directionOne', 'directionTwo'):
            vector = api.get(entity, attr)
            result[attr] = [vector.x, vector.y, vector.z] if vector is not None else None
            result[attr + 'Entity'] = selection(api, api.get(entity, attr + 'Entity'))
        for attr in ('isSymmetricInDirectionOne', 'isSymmetricInDirectionTwo'):
            result[attr] = api.get(entity, attr)
        suppressed = api.get(entity, 'suppressedElementsIds')
        result['suppressed_element_ids'] = list(suppressed) if suppressed is not None else None
        for attr in ('patternDistanceType', 'patternEntityType'):
            result[attr] = str(api.get(entity, attr))
    result['compute_option'] = str(api.get(entity, 'patternComputeOption'))
    return result


def body_record(api, body):
    box = body.boundingBox
    return {'name': body.name, 'token': token(body), 'solid': body.isSolid,
            'volume_mm3': body.volume * 1000.0, 'area_mm2': body.area * 100.0,
            'bbox_component_mm': [api.pt(box.minPoint), api.pt(box.maxPoint)]}


def run(context):
    app = adsk.core.Application.get()
    ui = app.userInterface
    document = None
    progress = None
    out = None
    try:
        home = Path(__file__).resolve().parent
        request_path = home / 'request.json'
        request = json.loads(request_path.read_text(encoding='utf-8-sig')) if request_path.exists() else {}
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
        def status(stage, **details):
            (out / 'status.json').write_text(json.dumps({'stage': stage, **details}), encoding='utf-8')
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
        mode = request.get('mode', 'history')
        if mode not in ('history', 'parameters', 'sketches'):
            raise ValueError('Unknown capture mode: ' + str(mode))
        rollback = bool(request.get('rollback_edges', False))
        progressive = bool(request.get('progressive_timeline', False))
        api.ROLLBACK_FOR_EDGES = rollback
        api.MEASURE_EACH_STEP = False
        original_describe = api.describe_feature
        def scoped_describe(entity, index=None):
            parent_name = api.get(owner(api, entity), 'name')
            if ((scopes and parent_name not in scopes) or mode == 'parameters'
                    or (mode == 'sketches' and type(entity).__name__ != 'Sketch')):
                return {'entity': type(entity).__name__, 'name': api.get(entity, 'name'),
                        'capture_skipped': 'outside requested component scope'}
            status('reading_feature', index=index, component=parent_name, name=api.get(entity, 'name'))
            # Keep the marker near the feature while reading its inputs. Restoring the end
            # of a large assembly after every edge pick would replay thousands of steps.
            if progressive and index is not None:
                design.timeline.markerPosition = index + 1
                adsk.doEvents()
            rec = original_describe(entity, index)
            rec.update(component_name=parent_name, component_token=token(owner(api, entity)),
                       token=token(entity), within_saved_marker=index is None or index < original_marker)
            if type(entity).__name__ not in ('RectangularPatternFeature', 'MirrorFeature', 'ConstructionPlane'):
                with (out / 'features.jsonl').open('a', encoding='utf-8') as journal:
                    journal.write(json.dumps({'index': index, **rec}, ensure_ascii=False) + '\n')
                return rec
            try:
                read_inputs = lambda: construction_inputs(api, entity)
                inputs = api.rolled_back_to(index, read_inputs) if rollback else read_inputs()
                if inputs is not None:
                    rec['construction_inputs'] = inputs
                else:
                    rec['construction_inputs_error'] = 'Inputs unavailable at the requested timeline state.'
            except Exception as exc:
                rec['construction_inputs_error'] = str(exc)
            with (out / 'features.jsonl').open('a', encoding='utf-8') as journal:
                journal.write(json.dumps({'index': index, **rec}, ensure_ascii=False) + '\n')
            return rec
        api.describe_feature = scoped_describe
        original_marker = design.timeline.markerPosition
        try:
            data = api.describe_design(design, document.dataFile, [source.stem])
        finally:
            if design.timeline.markerPosition != original_marker:
                design.timeline.markerPosition = original_marker
        original_count = len(data['timeline'])
        data['timeline'] = [r for r in data['timeline'] if not r.get('capture_skipped')]
        data['name'] = source.stem
        data['capture'] = {'source': str(source), 'consumed_selections_rolled_back': rollback,
                           'mode': mode, 'schema': '3detalki.fusion-api/3',
                           'progressive_timeline': progressive,
                           'original_marker_position': original_marker,
                           'final_marker_position': design.timeline.markerPosition,
                           'fusion_version': app.version,
                           'per_step_measurements': False, 'source_saved': False,
                           'components': sorted(scopes), 'complete_timeline': not bool(scopes) and mode == 'history',
                           'source_timeline_count': original_count,
                           'captured_timeline_count': len(data['timeline'])}
        data['capture']['entity_tokens'] = 'Opaque Fusion handles: resolve with Design.findEntityByToken; do not compare token strings.'
        data['root_component_token'] = token(design.rootComponent)
        status('reading_components')
        data['component_records'] = []
        for component in design.allComponents:
            data['component_records'].append({
                'name': component.name, 'token': token(component),
                'bodies': [body_record(api, b) for b in component.bRepBodies],
            })
        if data['timeline']:
            progress = ui.createProgressDialog()
            progress.isCancelButtonShown = True
            progress.show('Capture feature identities', '%v / %m', 0, len(data['timeline']), 1)
        for index, rec in enumerate(data['timeline']):
            if progress.wasCancelled:
                raise RuntimeError('Capture cancelled. Source was not saved.')
            source_index = rec.get('index', index)
            entity = design.timeline.item(source_index).entity
            rec['token'] = token(entity)
            try:
                component = owner(api, entity)
                rec['component_token'] = token(component)
                rec['component_name'] = api.get(component, 'name')
            except Exception:
                rec['component_token'] = None
            progress.progressValue = index + 1
        data['reference'] = api.measure(design)
        data['reference_scope'] = 'Visible solid bodies only; use component_records for hidden component bodies.'
        destination = out / 'history.json'
        destination.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding='utf-8')
        status('complete')
        if progress:
            progress.hide()
            adsk.doEvents()
            progress = None
        ui.messageBox('History captured:\n' + str(destination) + '\nThis capture is not yet a verified editable SolidCraft model.')
    except Exception:
        error = traceback.format_exc()
        if out:
            (out / 'capture-error.txt').write_text(error, encoding='utf-8')
        if progress:
            progress.hide()
        ui.messageBox('History capture failed:\n' + error)
    finally:
        if progress:
            progress.hide()
        if document:
            document.close(False)
