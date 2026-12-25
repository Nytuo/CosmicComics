import {
  AlignHorizontalJustifyCenter,
  AlignVerticalJustifyCenter,
  BookMarked,
  Languages,
  Maximize,
  Menu,
  Minimize,
  Move,
  SlidersHorizontal,
  Sparkles,
} from 'lucide-react';
import { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import UpscalerModelDownloadModal from '@/components/common/UpscalerModelDownloadModal.tsx';
import { Button } from '@/components/ui/button';
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from '@/components/ui/tooltip';
import { useTranslation } from 'react-i18next';
import SubMenu from './SubMenu.tsx';
import { isServerItem } from '@/lib/backend';
import { usePlatform } from '@/hooks/use-platform.ts';

interface ViewerHeaderProps {
  open: boolean;
  isFullscreen: boolean;
  onDrawerOpen: () => void;
  onGoBack: () => void;
  onFixWidth: () => void;
  onFixHeight: () => void;
  onRecenter: () => void;
  onToggleFullscreen: () => void;
  onOpenText: () => void;
  onOpenBookSettings: () => void;
  TBM: () => void;
  bookmarked: boolean;
  rotation: number;
  setRotation: (r: number) => void;
  zoomLevel: number;
  setZoomLevel: (z: number) => void;
  isMagnifierOn: boolean;
  setIsMagnifierOn: (v: boolean) => void;
  isUpscaling?: boolean;
  upscaleActive?: boolean;
  onToggleUpscale?: () => void;
}

export default function ViewerHeader({
  open,
  isFullscreen,
  onDrawerOpen,
  onGoBack,
  onFixWidth,
  onFixHeight,
  onRecenter,
  onToggleFullscreen,
  onOpenText,
  onOpenBookSettings,
  TBM,
  bookmarked,
  rotation,
  setRotation,
  zoomLevel,
  setZoomLevel,
  isMagnifierOn,
  setIsMagnifierOn,
  isUpscaling = false,
  upscaleActive: controlledUpscaleActive,
  onToggleUpscale,
}: ViewerHeaderProps) {
  const { t } = useTranslation();
  const { mobile, ai: localAi } = usePlatform();
  const ai = localAi && !isServerItem(localStorage.getItem('currentBook'));
  const [showUpscalerModal, setShowUpscalerModal] = useState(false);
  const [internalUpscaleActive, setInternalUpscaleActive] = useState(() => {
    return localStorage.getItem('cosmic_ai_upscale') === 'true';
  });

  const upscaleActive =
    controlledUpscaleActive !== undefined
      ? controlledUpscaleActive
      : internalUpscaleActive;

  async function handleToggleUpscale() {
    try {
      const exists = await invoke<boolean>('check_upscaler_model');
      if (!exists) {
        setShowUpscalerModal(true);
      } else if (onToggleUpscale) {
        onToggleUpscale();
      } else {
        const next = !internalUpscaleActive;
        setInternalUpscaleActive(next);
        localStorage.setItem('cosmic_ai_upscale', String(next));
      }
    } catch {
      setShowUpscalerModal(true);
    }
  }

  return (
    <>
      {ai && !mobile && (
        <UpscalerModelDownloadModal
          open={showUpscalerModal}
          onOpenChange={setShowUpscalerModal}
          onDownloaded={() => {
            if (onToggleUpscale && !upscaleActive) {
              onToggleUpscale();
            } else {
              setInternalUpscaleActive(true);
            }
            localStorage.setItem('cosmic_ai_upscale', 'true');
          }}
        />
      )}
      <header
        className={`fixed top-0 z-50 flex items-center h-16 pt-[env(safe-area-inset-top)] box-content border-b border-border bg-background/80 backdrop-blur transition-all duration-200 ${
          open ? 'md:ml-60 md:w-[calc(100%-240px)] w-full' : 'ml-0 w-full'
        }`}
      >
        <div className="flex items-center w-full px-4">
          <Tooltip>
            <TooltipTrigger asChild>
              <Button
                variant="ghost"
                size="icon"
                className={`mr-2 ${open ? 'hidden' : ''}`}
                aria-label={t('openDrawer')}
                onClick={onDrawerOpen}
              >
                <Menu className="h-5 w-5" />
              </Button>
            </TooltipTrigger>
            <TooltipContent>{t('openDrawer')}</TooltipContent>
          </Tooltip>

          <Tooltip>
            <TooltipTrigger asChild>
              <Button
                variant="ghost"
                size="icon"
                className="mr-2"
                onClick={onGoBack}
              >
                <BookMarked className="h-5 w-5" />
              </Button>
            </TooltipTrigger>
            <TooltipContent>{t('go_back')}</TooltipContent>
          </Tooltip>

          <div
            className={
              mobile
                ? 'ml-auto flex min-w-0 items-center overflow-x-auto'
                : undefined
            }
            style={
              mobile
                ? undefined
                : {
                    position: 'absolute',
                    left: '50%',
                    transform: 'translate(-50%, 0)',
                    width: 'auto',
                    height: 'auto',
                    display: 'flex',
                    justifyContent: 'center',
                    alignItems: 'center',
                  }
            }
          >
            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  variant="ghost"
                  size="icon"
                  className="mr-2"
                  onClick={onFixWidth}
                >
                  <AlignHorizontalJustifyCenter className="h-5 w-5" />
                </Button>
              </TooltipTrigger>
              <TooltipContent>{t('fix_width')}</TooltipContent>
            </Tooltip>

            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  variant="ghost"
                  size="icon"
                  className="mr-2"
                  onClick={onFixHeight}
                >
                  <AlignVerticalJustifyCenter className="h-5 w-5" />
                </Button>
              </TooltipTrigger>
              <TooltipContent>{t('fix_height')}</TooltipContent>
            </Tooltip>

            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  variant="ghost"
                  size="icon"
                  className="mr-2"
                  onClick={onRecenter}
                >
                  <Move className="h-5 w-5" />
                </Button>
              </TooltipTrigger>
              <TooltipContent>{t('recenter')}</TooltipContent>
            </Tooltip>

            {!mobile && (
              <Tooltip>
                <TooltipTrigger asChild>
                  <Button
                    variant="ghost"
                    size="icon"
                    className="mr-2"
                    onClick={onToggleFullscreen}
                  >
                    {isFullscreen ? (
                      <Minimize className="h-5 w-5" />
                    ) : (
                      <Maximize className="h-5 w-5" />
                    )}
                  </Button>
                </TooltipTrigger>
                <TooltipContent>{t('full_screen')}</TooltipContent>
              </Tooltip>
            )}

            {ai && !mobile && (
              <Tooltip>
                <TooltipTrigger asChild>
                  <Button
                    variant={upscaleActive ? 'secondary' : 'ghost'}
                    size="icon"
                    className="mr-2"
                    onClick={handleToggleUpscale}
                  >
                    <Sparkles
                      className={`h-5 w-5 ${isUpscaling ? 'animate-spin' : ''}`}
                    />
                  </Button>
                </TooltipTrigger>
                <TooltipContent>
                  {isUpscaling
                    ? 'Upscaling this page…'
                    : upscaleActive
                      ? 'AI upscaling on (Real-ESRGAN)'
                      : 'Enable AI upscaling (Real-ESRGAN)'}
                </TooltipContent>
              </Tooltip>
            )}

            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  variant="ghost"
                  size="icon"
                  className="mr-2"
                  aria-label={t('page_text')}
                  onClick={onOpenText}
                >
                  <Languages className="h-5 w-5" />
                </Button>
              </TooltipTrigger>
              <TooltipContent>{t('page_text')}</TooltipContent>
            </Tooltip>
            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  variant="ghost"
                  size="icon"
                  className="mr-2"
                  onClick={onOpenBookSettings}
                >
                  <SlidersHorizontal className="h-5 w-5" />
                </Button>
              </TooltipTrigger>
              <TooltipContent>{t('book_settings')}</TooltipContent>
            </Tooltip>

            <SubMenu
              TBM={TBM}
              bookmarked={bookmarked}
              rotation={rotation}
              setRotation={setRotation}
              zoomLevel={zoomLevel}
              setZoomLevel={setZoomLevel}
              isMagnifierOn={isMagnifierOn}
              setIsMagnifierOn={setIsMagnifierOn}
            />
          </div>
        </div>
      </header>
    </>
  );
}
