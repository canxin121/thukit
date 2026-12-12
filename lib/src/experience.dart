part of '../tsinghua_kit.dart';

/// The user's optional dormitory address details, scoped to the Identity
/// account that owns the preferences.
class DormitoryLocationPreference {
  const DormitoryLocationPreference({
    this.campus,
    this.building,
    this.floor,
    this.room,
  });

  final String? campus;
  final String? building;
  final String? floor;
  final String? room;
}

/// A saved laundry building reference. [provider] must remain paired with
/// [buildingId] because building IDs are issued within one vendor's catalog.
class LaundryBuildingPreference {
  const LaundryBuildingPreference({
    required this.provider,
    required this.buildingId,
  });

  final String provider;
  final String buildingId;
}

/// User-selected dashboard and location preferences for one verified account.
class ExperiencePreferences {
  ExperiencePreferences({
    required this.compact,
    required this.autoRefresh,
    required this.preload,
    required List<String> sectionOrder,
    required List<String> hiddenSections,
    required List<String> pinnedServices,
    this.dormitory,
    this.laundryBuilding,
  })  : sectionOrder = List.unmodifiable(sectionOrder),
        hiddenSections = List.unmodifiable(hiddenSections),
        pinnedServices = List.unmodifiable(pinnedServices);

  final bool compact;
  final bool autoRefresh;
  final bool preload;
  final List<String> sectionOrder;
  final List<String> hiddenSections;
  final List<String> pinnedServices;
  final DormitoryLocationPreference? dormitory;
  final LaundryBuildingPreference? laundryBuilding;
}

/// Local reads and writes for the authenticated account's experience settings.
class ExperienceClient {
  ExperienceClient._(this._handle);

  final native.ClientHandle _handle;

  Future<ExperiencePreferences> loadPreferences() async =>
      _experiencePreferences(await _handle.loadExperiencePreferences());

  Future<ExperiencePreferences> savePreferences(
    ExperiencePreferences preferences,
  ) async =>
      _experiencePreferences(
        await _handle.saveExperiencePreferences(
          preferences: _experiencePreferencesDto(preferences),
        ),
      );
}

ExperiencePreferences _experiencePreferences(
  native.ExperiencePreferencesDto value,
) =>
    ExperiencePreferences(
      compact: value.compact,
      autoRefresh: value.autoRefresh,
      preload: value.preload,
      sectionOrder: value.sectionOrder,
      hiddenSections: value.hiddenSections,
      pinnedServices: value.pinnedServices,
      dormitory: value.dormitory == null
          ? null
          : DormitoryLocationPreference(
              campus: value.dormitory!.campus,
              building: value.dormitory!.building,
              floor: value.dormitory!.floor,
              room: value.dormitory!.room,
            ),
      laundryBuilding: value.laundryBuilding == null
          ? null
          : LaundryBuildingPreference(
              provider: value.laundryBuilding!.provider,
              buildingId: value.laundryBuilding!.buildingId,
            ),
    );

native.ExperiencePreferencesDto _experiencePreferencesDto(
  ExperiencePreferences value,
) =>
    native.ExperiencePreferencesDto(
      compact: value.compact,
      autoRefresh: value.autoRefresh,
      preload: value.preload,
      sectionOrder: value.sectionOrder,
      hiddenSections: value.hiddenSections,
      pinnedServices: value.pinnedServices,
      dormitory: value.dormitory == null
          ? null
          : native.DormitoryLocationPreferenceDto(
              campus: value.dormitory!.campus,
              building: value.dormitory!.building,
              floor: value.dormitory!.floor,
              room: value.dormitory!.room,
            ),
      laundryBuilding: value.laundryBuilding == null
          ? null
          : native.LaundryBuildingPreferenceDto(
              provider: value.laundryBuilding!.provider,
              buildingId: value.laundryBuilding!.buildingId,
            ),
    );
