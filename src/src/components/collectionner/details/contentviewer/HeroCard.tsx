import { useTranslation } from 'react-i18next';
import {
  ArrowLeft,
  BookOpen,
  Pencil,
  Heart,
  ExternalLink,
  RefreshCw,
  SearchCheck,
  Calendar,
  Trash2,
  FolderOpen,
  Gauge,
} from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Progress } from '@/components/ui/progress';
import { Card, CardContent } from '@/components/ui/card';
import { Separator } from '@/components/ui/separator';
import { ActionButton } from '../../../common/ActionButton.tsx';
import type { DisplayBook, DisplaySeries } from '@/interfaces/IDisplayBook.ts';
import { providerEnum } from '@/utils/utils.ts';
import { openPath } from '@tauri-apps/plugin-opener';
import { canEdit, isServerItem } from '@/lib/backend';
import { ToasterHandler } from '../../../common/ToasterHandler.tsx';
import { useMobileLayout } from '@/hooks/use-mobile-layout.ts';
import MobileHeroCard from '@/components/mobile/MobileHeroCard.tsx';
import AddToListButton from '@/components/collectionner/lists/AddToListButton.tsx';
import Stars from '@/components/collectionner/review/Stars.tsx';
import WantButton from '@/components/collectionner/lists/WantButton.tsx';
import OfflineButton from '@/components/collectionner/server/OfflineButton.tsx';
import { DownloaderAction, type HeroCardProps } from './heroShared.tsx';

function DesktopHeroCard({
  TheBook,
  type,
  provider,
  externalUrl,
  coverUrl,
  title,
  dateDisplay,
  rating,
  favorite,
  hasFile,
  downloadProgress: downloadProgress,
  onDownloaderDetailPage: onDownloaderDetailPage,
  onPlay,
  onFavoriteToggle,
  onStatusRead,
  onStatusReading,
  onStatusUnread,
  onRatingChange,
  onEditClick,
  onRefreshMeta,
  onRematchClick,
  onDelete,
  onBack,
  statusBadge,
  remote,
  playLabel,
  extraActions,
  progress,
}: HeroCardProps) {
  const { t } = useTranslation();
  const isVolume = type === 'volume';
  const book = TheBook as DisplayBook;
  const series = TheBook as DisplaySeries;
  const onServer = isServerItem(TheBook.id);
  const editable = !remote && canEdit(TheBook.id);
  const matched = provider !== providerEnum.MANUAL && !isNaN(provider);
  // A server's books come from its folders, so all of them can be matched.
  const canRematch = matched || onServer;

  return (
    <>
      {onBack && (
        <Button
          variant="ghost"
          size="sm"
          onClick={onBack}
          className="fixed top-[calc(env(safe-area-inset-top)+3.5rem)] md:top-0 m-2 z-50 gap-1.5 bg-background/80 backdrop-blur-sm hover:bg-background/90 shadow-md mb-4 w-fit"
        >
          <ArrowLeft className="h-4 w-4" />
          <span className="text-sm">{t('back')}</span>
        </Button>
      )}

      <Card className="overflow-hidden border-0 bg-card/80 backdrop-blur-sm">
        <CardContent className="p-0">
          <div className="flex flex-col md:flex-row gap-6 p-6">
            <div className="shrink-0 mx-auto md:mx-0">
              <div className="relative group">
                <img
                  id="ImgColCover"
                  src={coverUrl}
                  alt={title}
                  className="rounded-lg shadow-2xl object-contain w-48 h-72 md:w-56 md:h-80 transition-transform"
                />
                {hasFile && isVolume && (
                  <button
                    onClick={onPlay}
                    className="absolute inset-0 flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity rounded-lg cursor-pointer"
                  >
                    <div className="bg-primary rounded-full p-3 shadow-lg">
                      <BookOpen className="h-8 w-8 text-primary-foreground fill-primary-foreground" />
                    </div>
                  </button>
                )}
              </div>
            </div>

            <div className="flex-1 min-w-0 space-y-4">
              <div>
                <h1 className="text-2xl md:text-3xl font-bold tracking-tight leading-tight">
                  {externalUrl ? (
                    <a
                      href={externalUrl}
                      target="_blank"
                      className="hover:underline inline-flex items-center gap-1.5"
                    >
                      {title}
                      <ExternalLink className="h-4 w-4 shrink-0 text-muted-foreground" />
                    </a>
                  ) : (
                    title
                  )}
                </h1>

                <DownloaderAction
                  TheBook={TheBook}
                  provider={provider}
                  downloadProgress={downloadProgress}
                  onDownloaderDetailPage={onDownloaderDetailPage}
                />
              </div>

              <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm text-muted-foreground">
                {statusBadge}
                {dateDisplay && dateDisplay !== '?' && (
                  <span className="flex items-center gap-1.5">
                    <Calendar className="h-4 w-4" />
                    {dateDisplay}
                  </span>
                )}
                {type === 'series' &&
                  provider !== providerEnum.Marvel &&
                  !!series.score && (
                    <span className="flex items-center gap-1.5">
                      <Gauge className="h-4 w-4" />
                      {Math.round(series.score)} / 100
                    </span>
                  )}
              </div>

              {!remote && (
                <Stars
                  value={rating}
                  onChange={onRatingChange}
                  size="size-5"
                  className="-ml-2.5 [&>button]:size-9"
                />
              )}

              {progress && (
                <div className="max-w-sm space-y-1.5">
                  <Progress
                    value={
                      progress.total
                        ? (100 * progress.read) / progress.total
                        : 0
                    }
                    className="h-2"
                  />
                  <p className="text-sm text-muted-foreground">
                    {progress.label}
                  </p>
                </div>
              )}

              <Separator />

              <div className="space-y-3">
                {isVolume && (
                  <>
                    <div className="flex flex-wrap items-center gap-2">
                      <Button
                        variant="default"
                        size="sm"
                        onClick={onPlay}
                        disabled={!hasFile}
                        className="gap-1.5"
                      >
                        <BookOpen className="h-4 w-4" />
                        {playLabel ?? (hasFile ? t('mkread') : t('noFile'))}
                      </Button>
                      {extraActions}
                      <OfflineButton item={TheBook} isBook />
                      {!remote && <WantButton item={TheBook} />}
                      {!remote && <AddToListButton item={TheBook} />}
                    </div>
                    <div className="flex flex-wrap items-start gap-2">
                      <ActionButton
                        type="done"
                        status={book.read}
                        onClick={onStatusRead}
                        unsettext={t('mkread')}
                        settext={t('READ')}
                      />
                      {onStatusReading && (
                        <ActionButton
                          type="doing"
                          status={book.reading}
                          onClick={onStatusReading}
                          unsettext={t('mkreading')}
                          settext={t('READING')}
                        />
                      )}
                      <ActionButton
                        type="todo"
                        status={book.unread}
                        onClick={onStatusUnread}
                        unsettext={t('mkunread')}
                        settext={t('mkunread')}
                      />
                      <ActionButton
                        type="favorite"
                        status={favorite}
                        onClick={onFavoriteToggle}
                        unsettext={t('toogle_fav')}
                        settext={t('favoriteParenthesis')}
                      />
                    </div>
                  </>
                )}

                {!isVolume && (
                  <div className="flex flex-wrap items-center gap-2">
                    <Button
                      variant="outline"
                      size="sm"
                      onClick={onFavoriteToggle}
                      aria-pressed={favorite}
                      className="gap-1.5"
                    >
                      <Heart
                        className={
                          'h-4 w-4' +
                          (favorite ? ' fill-red-500 text-red-500' : '')
                        }
                      />
                      {t('favorite')}
                    </Button>
                    <OfflineButton item={TheBook} isBook={false} />
                    <WantButton item={TheBook} />
                    <AddToListButton item={TheBook} />
                  </div>
                )}

                {editable && (
                  <div className="flex items-center gap-1 rounded-md border border-border bg-muted/40 p-1 w-fit">
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={onEditClick}
                      className="gap-1.5 h-8 px-2.5"
                    >
                      <Pencil className="h-3.5 w-3.5" />
                      <span className="hidden sm:inline text-xs">
                        {t('EDIT')}
                      </span>
                    </Button>

                    {!onServer && (
                      <>
                        <Separator orientation="vertical" className="h-5" />
                        <Button
                          variant="ghost"
                          size="sm"
                          onClick={async () => {
                            try {
                              await openPath(TheBook.path);
                            } catch (error) {
                              console.error(error);
                              ToasterHandler(t('errorOpeningFolder'), 'error');
                            }
                          }}
                          className="gap-1.5 h-8 px-2.5"
                        >
                          <FolderOpen className="h-3.5 w-3.5" />
                          <span className="hidden sm:inline text-xs">
                            {t('open-folder')}
                          </span>
                        </Button>
                      </>
                    )}

                    {provider !== providerEnum.MANUAL && !isNaN(provider) && (
                      <>
                        <Separator orientation="vertical" className="h-5" />
                        <Button
                          variant="ghost"
                          size="sm"
                          onClick={onRefreshMeta}
                          className="gap-1.5 h-8 px-2.5"
                        >
                          <RefreshCw className="h-3.5 w-3.5" />
                          <span className="hidden sm:inline text-xs">
                            {t('refreshMetadata')}
                          </span>
                        </Button>
                      </>
                    )}

                    {canRematch && (
                      <>
                        <Separator orientation="vertical" className="h-5" />
                        <Button
                          variant="ghost"
                          size="sm"
                          onClick={onRematchClick}
                          className="gap-1.5 h-8 px-2.5"
                        >
                          <SearchCheck className="h-3.5 w-3.5" />
                          <span className="hidden sm:inline text-xs">
                            {t('rematch')}
                          </span>
                        </Button>
                      </>
                    )}

                    {(provider === providerEnum.MANUAL || isNaN(provider)) &&
                      onDelete && (
                        <>
                          <Separator orientation="vertical" className="h-5" />
                          <Button
                            variant="ghost"
                            size="sm"
                            className="gap-1.5 h-8 px-2.5 text-destructive hover:text-destructive hover:bg-destructive/10"
                            onClick={onDelete}
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                            <span className="hidden sm:inline text-xs">
                              {t('DELETE')}
                            </span>
                          </Button>
                        </>
                      )}
                  </div>
                )}
              </div>
            </div>
          </div>
        </CardContent>
      </Card>
    </>
  );
}

export function HeroCard(props: HeroCardProps) {
  const mobile = useMobileLayout();
  return mobile ? (
    <MobileHeroCard {...props} />
  ) : (
    <DesktopHeroCard {...props} />
  );
}
