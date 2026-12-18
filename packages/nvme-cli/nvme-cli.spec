Name: %{_cross_os}nvme-cli
Version: 3.3
Release: 1%{?dist}
Epoch: 1
Summary: CLI to interact with NVMe devices
License: LGPL-2.1-or-later AND GPL-2.0-only AND CC0-1.0 AND MIT
URL: https://github.com/linux-nvme/nvme-cli
Source0: https://github.com/linux-nvme/nvme-cli/archive/v%{version}/nvme-cli-%{version}.tar.gz

BuildRequires: meson
BuildRequires: %{_cross_os}glibc-devel
BuildRequires: %{_cross_os}libjson-c-devel
Requires: %{_cross_os}libjson-c

%description
%{summary}.

%prep
%autosetup -n nvme-cli-%{version} -p1

%build
CONFIGURE_OPTS=(
 -Ddocs=false
 -Djson-c=enabled
 -Dpython=disabled
 -Dopenssl=disabled
 -Dkeyutils=disabled
 -Dlibkmod=disabled
 -Dlibarchive=disabled
 -Dnvme-discoverd=disabled
 -Dnvme-keysd=disabled
 -Dkmip=disabled
 -Dmdns=disabled
 -Dnvmf-autoconnect=disabled
 -Dplugin-modules=disabled
 -Dtests=false
 -Dexamples=false
)

%cross_meson "${CONFIGURE_OPTS[@]}"
%cross_meson_build

%install
DESTDIR=%{buildroot} %{__meson} install -C %{_cross_target} \
  --no-rebuild --tags runtime

%files
%license LICENSE LICENSES
%{_cross_attribution_file}
%{_cross_sbindir}/nvme
%{_cross_libdir}/libnvme3.so.*
%exclude %{_cross_datadir}

%changelog
