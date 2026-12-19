//! Pruebas del panel de agentes de la pestaña (Fase 18b, informe §4.4, §6.2 y
//! §6.5; checklist, «Panel de agentes en la pestaña»): `prefijo k` lo abre
//! encima del terminal y nunca se abre solo; ninguna tecla ni pegado se cuela
//! entre el panel y el terminal (tampoco la de cierre, ni con la contraseña a
//! medias y la petición cancelada: «YA NO PENDIENTE»); la petición elegida se
//! ve entera y `Ctrl+K` aprueba lo visto entero; `x` con motivo; el panel y la
//! vista Agentes resuelven la misma cola; `m` con el destino fijo y
//! PREPARADO, `t`, `s` y `a`; el resumen FIN del host; y `prefijo k` en una
//! pestaña de escritorio. Sin hilos, red ni servidor: `App::de_prueba` y el
//! bucle real sobre un `TestBackend`, como `agentes_aprobacion_ui`.
//!
//! Contrato del Sprint 3: las pruebas las escribe la ola 2
//! (`CONTRATO-S3-OLA2`).

#[test]
fn el_panel_de_agentes_existe_en_el_contrato() {
    let panel = magi::app::agentes_panel::PanelAgentes::nuevo(1, "web-01");
    assert_eq!(panel.host, "web-01");
    assert!(panel.elegida.is_none());
}
